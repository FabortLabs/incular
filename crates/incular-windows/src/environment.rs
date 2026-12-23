use crate::system_listener::{SystemChange, SystemListener};
use incular_config::InputCapabilities;
use incular_platform::{
    PlatformLifecycle, SystemEnvironmentPreferences, canonicalize_system_locales,
};
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};
use windows::{Foundation::TypedEventHandler, UI::ViewManagement::UISettings, core::IInspectable};
use windows_sys::Win32::UI::{
    Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
    WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, NID_EXTERNAL_PEN,
        NID_EXTERNAL_TOUCH, NID_INTEGRATED_PEN, NID_INTEGRATED_TOUCH, SM_DIGITIZER,
        SM_MOUSEPRESENT, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    },
};

#[derive(Clone)]
pub(crate) struct WindowsEnvironmentState {
    inner: Arc<Inner>,
}

struct Inner {
    settings_dirty: AtomicBool,
    displays_dirty: AtomicBool,
    active: AtomicBool,
    suspended: AtomicBool,
    lifecycle: Mutex<VecDeque<PlatformLifecycle>>,
    text_scale_watch: Mutex<Option<TextScaleWatch>>,
    system_listener: Mutex<Option<SystemListener>>,
}

struct TextScaleWatch {
    settings: UISettings,
    token: i64,
}

impl Drop for TextScaleWatch {
    fn drop(&mut self) {
        // UISettings is agile (`Send + Sync` in windows-rs), so the handler
        // may be removed safely even if the final provider clone is released
        // away from the event-loop callback that installed it.
        let _ = self.settings.RemoveTextScaleFactorChanged(self.token);
    }
}

impl Inner {
    fn note(&self, change: SystemChange) {
        match change {
            SystemChange::Displays => self.displays_dirty.store(true, Ordering::Release),
            SystemChange::Preferences => {
                // The work area is a setting, so a settings change may move
                // a taskbar as well.
                self.displays_dirty.store(true, Ordering::Release);
                self.settings_dirty.store(true, Ordering::Release);
            }
            SystemChange::Activated(active) => {
                let changed = self.active.swap(active, Ordering::AcqRel) != active;
                if !self.suspended.load(Ordering::Acquire) {
                    if changed {
                        self.report(if active {
                            PlatformLifecycle::Active
                        } else {
                            PlatformLifecycle::Inactive
                        });
                    }
                } else if active {
                    // Someone is using the application, so the computer is
                    // awake whether or not Windows said so.
                    self.wake_up();
                }
            }
            SystemChange::Suspending => {
                if !self.suspended.swap(true, Ordering::AcqRel) {
                    self.report(PlatformLifecycle::Suspended);
                }
            }
            SystemChange::Resumed => self.wake_up(),
        }
    }

    /// Leaves the suspended state for the one the application is in now: the
    /// user may have switched away as the computer went to sleep.
    fn wake_up(&self) {
        if self.suspended.swap(false, Ordering::AcqRel) {
            self.report(if self.active.load(Ordering::Acquire) {
                PlatformLifecycle::Resumed
            } else {
                PlatformLifecycle::Inactive
            });
        }
    }

    fn report(&self, lifecycle: PlatformLifecycle) {
        self.lifecycle
            .lock()
            .expect("Windows lifecycle queue")
            .push_back(lifecycle);
    }
}

impl Default for WindowsEnvironmentState {
    fn default() -> Self {
        let active = query_application_active();
        Self {
            inner: Arc::new(Inner {
                settings_dirty: AtomicBool::new(false),
                displays_dirty: AtomicBool::new(true),
                active: AtomicBool::new(active),
                suspended: AtomicBool::new(false),
                lifecycle: Mutex::new(VecDeque::new()),
                text_scale_watch: Mutex::new(None),
                system_listener: Mutex::new(None),
            }),
        }
    }
}

impl WindowsEnvironmentState {
    pub(crate) fn preferences(&self) -> SystemEnvironmentPreferences {
        let locales = canonicalize_system_locales(sys_locale::get_locales());
        SystemEnvironmentPreferences {
            locales: (!locales.is_empty()).then_some(locales),
            text_scale: query_text_scale_factor(),
            reduced_motion: query_client_area_animation().map(|enabled| !enabled),
            high_contrast: query_high_contrast(),
            input: Some(query_input_capabilities()),
            ..SystemEnvironmentPreferences::default()
        }
    }

    pub(crate) fn application_active(&self) -> bool {
        self.inner.active.load(Ordering::Acquire)
    }

    pub(crate) fn take_settings_change(&self) -> bool {
        self.inner.settings_dirty.swap(false, Ordering::AcqRel)
    }

    /// Whether the displays may have changed since the last call. Always
    /// true while nothing listens for such changes.
    pub(crate) fn take_display_change(&self) -> bool {
        let changed = self.inner.displays_dirty.swap(false, Ordering::AcqRel);
        changed
            || self
                .inner
                .system_listener
                .lock()
                .expect("Windows system listener mutex")
                .is_none()
    }

    pub(crate) fn take_lifecycle_events(&self) -> Vec<PlatformLifecycle> {
        self.inner
            .lifecycle
            .lock()
            .expect("Windows lifecycle queue")
            .drain(..)
            .collect()
    }

    /// Must be called on the thread running the event loop.
    pub(crate) fn start_watch(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.listen_to_system(wake.clone());
        let mut installed = self
            .inner
            .text_scale_watch
            .lock()
            .expect("Windows text-scale watcher mutex");
        if installed.is_some() {
            return;
        }

        let Ok(settings) = UISettings::new() else {
            // Older/unsupported Windows environments keep text_scale absent;
            // the portable provider will reset it to the documented default.
            return;
        };
        let weak: Weak<Inner> = Arc::downgrade(&self.inner);
        let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            if let Some(inner) = weak.upgrade() {
                inner.settings_dirty.store(true, Ordering::Release);
                wake();
            }
            Ok(())
        });
        let Ok(token) = settings.TextScaleFactorChanged(&handler) else {
            return;
        };
        *installed = Some(TextScaleWatch { settings, token });
    }

    fn listen_to_system(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        let mut installed = self
            .inner
            .system_listener
            .lock()
            .expect("Windows system listener mutex");
        if installed.is_some() {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        *installed = SystemListener::new(move |change| {
            if let Some(inner) = weak.upgrade() {
                inner.note(change);
                wake();
            }
        });
        // Nothing listened between the first query and now.
        self.inner
            .active
            .store(query_application_active(), Ordering::Release);
    }
}

fn query_application_active() -> bool {
    // SAFETY: both Win32 functions are process-global, synchronous queries.
    let foreground = unsafe { GetForegroundWindow() };
    if foreground == 0 {
        return false;
    }
    let mut process_id = 0;
    // SAFETY: `process_id` is writable for the duration of the query and the
    // foreground HWND is borrowed only by value.
    unsafe { GetWindowThreadProcessId(foreground, &mut process_id) };
    process_id == std::process::id()
}

fn query_client_area_animation() -> Option<bool> {
    let mut enabled: i32 = 0;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into `enabled` and
    // retains no pointer after the synchronous call.
    (unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    } != 0)
        .then_some(enabled != 0)
}

fn query_text_scale_factor() -> Option<f32> {
    let scale = UISettings::new().ok()?.TextScaleFactor().ok()?;
    // Windows documents TextScaleFactor as 1.0 through 2.25. Reject malformed
    // native values rather than clamping them into a framework guess.
    if !scale.is_finite() || !(1.0..=2.25).contains(&scale) {
        return None;
    }
    Some(scale as f32)
}

fn query_high_contrast() -> Option<bool> {
    let mut value = HIGHCONTRASTW {
        cbSize: u32::try_from(std::mem::size_of::<HIGHCONTRASTW>()).ok()?,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    // SAFETY: SPI_GETHIGHCONTRAST writes the correctly-sized stack value and
    // retains no pointer after the synchronous call.
    (unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            value.cbSize,
            (&mut value as *mut HIGHCONTRASTW).cast(),
            0,
        )
    } != 0)
        .then_some(value.dwFlags & HCF_HIGHCONTRASTON != 0)
}

fn query_input_capabilities() -> InputCapabilities {
    // SAFETY: GetSystemMetrics is a synchronous process-global query with no
    // borrowed memory. A zero digitizer mask truthfully means no reported
    // touch/pen digitizer; keyboard capability becomes true after a real Winit
    // keyboard event because Win32 has no corresponding presence metric.
    let mouse = unsafe { GetSystemMetrics(SM_MOUSEPRESENT) } != 0;
    let digitizer = unsafe { GetSystemMetrics(SM_DIGITIZER) } as u32;
    InputCapabilities {
        mouse,
        touch: digitizer & (NID_INTEGRATED_TOUCH | NID_EXTERNAL_TOUCH) != 0,
        keyboard: false,
        stylus: digitizer & (NID_INTEGRATED_PEN | NID_EXTERNAL_PEN) != 0,
        trackpad: false,
    }
}

#[cfg(test)]
#[path = "../tests/unit/environment.rs"]
mod tests;

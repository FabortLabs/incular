//! Application-scoped system preference snapshot. Native status is read only;
//! unavailable signals never become invented false values.
mod settings;

use ashpd::desktop::settings::Settings;
use futures_util::StreamExt;
use incular_platform::{
    NativeWindowSystem, SystemEnvironmentPreferences, canonicalize_system_locales,
    system_text_scale,
};
use std::sync::{
    Arc, Mutex, RwLock, Weak,
    atomic::{AtomicBool, Ordering},
};
use tokio::task::AbortHandle;

/// The settings that hold the desktop's text size, as Flutter reads it. The
/// portal passes them on, also for some desktops other than GNOME.
const INTERFACE_NAMESPACE: &str = "org.gnome.desktop.interface";
const TEXT_SCALING_FACTOR_KEY: &str = "text-scaling-factor";

#[derive(Clone)]
pub(crate) struct LinuxEnvironmentState {
    inner: Arc<Inner>,
}

struct Inner {
    preferences: RwLock<SystemEnvironmentPreferences>,
    sources: Mutex<settings::Sources>,
    gnome_direct_settings: bool,
    dirty: AtomicBool,
    watching: AtomicBool,
    /// Whether the scale of a window already holds the text size.
    text_size_in_window_scale: AtomicBool,
    motion_fallback_started: AtomicBool,
    reader_fallback_started: AtomicBool,
    tasks: Mutex<Vec<AbortHandle>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        for task in self.tasks.get_mut().expect("environment tasks").drain(..) {
            task.abort();
        }
    }
}

impl Default for LinuxEnvironmentState {
    fn default() -> Self {
        Self::with_gnome_direct_settings(settings::gnome_session())
    }
}

impl LinuxEnvironmentState {
    fn with_gnome_direct_settings(gnome_direct_settings: bool) -> Self {
        let locales = canonicalize_system_locales(sys_locale::get_locales());
        Self {
            inner: Arc::new(Inner {
                preferences: RwLock::new(SystemEnvironmentPreferences {
                    locales: (!locales.is_empty()).then_some(locales),
                    ..SystemEnvironmentPreferences::default()
                }),
                sources: Mutex::new(settings::Sources::default()),
                gnome_direct_settings,
                dirty: AtomicBool::new(false),
                watching: AtomicBool::new(false),
                text_size_in_window_scale: AtomicBool::new(false),
                motion_fallback_started: AtomicBool::new(false),
                reader_fallback_started: AtomicBool::new(false),
                tasks: Mutex::default(),
            }),
        }
    }

    pub(crate) fn preferences(&self) -> SystemEnvironmentPreferences {
        self.inner
            .preferences
            .read()
            .expect("Linux environment preferences")
            .clone()
    }

    pub(crate) fn take_change(&self) -> bool {
        self.inner.dirty.swap(false, Ordering::AcqRel)
    }

    /// Tells which window system the windows open on, before
    /// [`Self::start_watch`]. On X11 the desktop multiplies the text size into
    /// `Xft.dpi`, from which Winit takes the scale of the whole window.
    /// Reading the setting there too would count it twice.
    pub(crate) fn set_window_system(&self, system: NativeWindowSystem) {
        self.inner
            .text_size_in_window_scale
            .store(system == NativeWindowSystem::X11, Ordering::Release);
    }

    pub(crate) fn start_watch(
        &self,
        tokio: incular_runtime::TokioHandle,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        if self.inner.watching.swap(true, Ordering::AcqRel) {
            return;
        }
        spawn_watch(
            &self.inner,
            &tokio,
            settings::watch_portal(Arc::downgrade(&self.inner), wake.clone()),
        );
        spawn_watch(
            &self.inner,
            &tokio,
            settings::watch_reader(Arc::downgrade(&self.inner), wake.clone()),
        );
        if self.inner.text_size_in_window_scale.load(Ordering::Acquire) {
            return;
        }
        spawn_watch(
            &self.inner,
            &tokio,
            watch_text_size(Arc::downgrade(&self.inner), wake),
        );
    }
}

fn spawn_watch(
    inner: &Arc<Inner>,
    tokio: &incular_runtime::TokioHandle,
    future: impl std::future::Future<Output = ()> + Send + 'static,
) {
    // Watches hold Weak rather than Inner, so the last provider drops and
    // aborts every pending signal subscription/child process.
    let task = tokio.spawn(future).abort_handle();
    inner.tasks.lock().expect("environment tasks").push(task);
}

async fn watch_text_size(state: Weak<Inner>, wake: Arc<dyn Fn() + Send + Sync>) {
    let Ok(settings) = Settings::new().await else {
        return;
    };
    let update = |factor: f64| {
        if let Some(inner) = state.upgrade() {
            update_text_scale(&inner, factor, wake.as_ref());
        }
    };
    if let Ok(factor) = settings
        .read::<f64>(INTERFACE_NAMESPACE, TEXT_SCALING_FACTOR_KEY)
        .await
    {
        update(factor);
    }
    let Ok(mut changes) = settings
        .receive_setting_changed_with_args::<f64>(INTERFACE_NAMESPACE, TEXT_SCALING_FACTOR_KEY)
        .await
    else {
        return;
    };
    while let Some(change) = changes.next().await {
        if let Ok(factor) = change {
            update(factor);
        }
    }
}

fn update_text_scale(inner: &Inner, factor: f64, wake: &dyn Fn()) {
    let text_scale = system_text_scale(factor);
    let changed = {
        let mut preferences = inner
            .preferences
            .write()
            .expect("Linux environment preferences");
        if preferences.text_scale == text_scale {
            false
        } else {
            preferences.text_scale = text_scale;
            true
        }
    };
    publish_change(inner, changed, wake);
}

fn publish_change(inner: &Inner, changed: bool, wake: &dyn Fn()) {
    if changed && !inner.dirty.swap(true, Ordering::AcqRel) {
        wake();
    }
}

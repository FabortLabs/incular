//! Application-scoped system preference snapshot. Native status is read only;
//! unavailable signals never become invented false values.
mod settings;

use incular_platform::{SystemEnvironmentPreferences, canonicalize_system_locales};
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use tokio::task::AbortHandle;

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
            settings::watch_reader(Arc::downgrade(&self.inner), wake),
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

fn publish_change(inner: &Inner, changed: bool, wake: &dyn Fn()) {
    if changed && !inner.dirty.swap(true, Ordering::AcqRel) {
        wake();
    }
}

use ashpd::desktop::settings::{Contrast, ReducedMotion, Settings};
use futures_util::StreamExt;
use incular_platform::{
    NativeWindowSystem, SystemEnvironmentPreferences, canonicalize_system_locales,
    system_text_scale,
};
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};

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
    dirty: AtomicBool,
    watching: AtomicBool,
    /// Whether the scale of a window already holds the text size.
    text_size_in_window_scale: AtomicBool,
}

impl Default for LinuxEnvironmentState {
    fn default() -> Self {
        let locales = canonicalize_system_locales(sys_locale::get_locales());
        Self {
            inner: Arc::new(Inner {
                preferences: RwLock::new(SystemEnvironmentPreferences {
                    locales: (!locales.is_empty()).then_some(locales),
                    ..SystemEnvironmentPreferences::default()
                }),
                dirty: AtomicBool::new(false),
                watching: AtomicBool::new(false),
                text_size_in_window_scale: AtomicBool::new(false),
            }),
        }
    }
}

impl LinuxEnvironmentState {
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

        let state = self.inner.clone();
        let wake_reduced = wake.clone();
        tokio.spawn(async move {
            let Ok(settings) = Settings::new().await else {
                return;
            };
            if let Ok(value) = settings.reduced_motion().await {
                update_reduced_motion(&state, value, wake_reduced.as_ref());
            }
            let Ok(mut changes) = settings.receive_reduced_motion_changed().await else {
                return;
            };
            while let Some(value) = changes.next().await {
                update_reduced_motion(&state, value, wake_reduced.as_ref());
            }
        });

        let state = self.inner.clone();
        let wake_contrast = wake.clone();
        tokio.spawn(async move {
            let Ok(settings) = Settings::new().await else {
                return;
            };
            if let Ok(value) = settings.contrast().await {
                update_contrast(&state, value, wake_contrast.as_ref());
            }
            let Ok(mut changes) = settings.receive_contrast_changed().await else {
                return;
            };
            while let Some(value) = changes.next().await {
                update_contrast(&state, value, wake_contrast.as_ref());
            }
        });

        if self.inner.text_size_in_window_scale.load(Ordering::Acquire) {
            return;
        }
        let state = self.inner.clone();
        tokio.spawn(async move {
            let Ok(settings) = Settings::new().await else {
                return;
            };
            if let Ok(factor) = settings
                .read::<f64>(INTERFACE_NAMESPACE, TEXT_SCALING_FACTOR_KEY)
                .await
            {
                update_text_scale(&state, factor, wake.as_ref());
            }
            let Ok(mut changes) = settings
                .receive_setting_changed_with_args::<f64>(
                    INTERFACE_NAMESPACE,
                    TEXT_SCALING_FACTOR_KEY,
                )
                .await
            else {
                return;
            };
            while let Some(change) = changes.next().await {
                if let Ok(factor) = change {
                    update_text_scale(&state, factor, wake.as_ref());
                }
            }
        });
    }
}

fn update_reduced_motion(inner: &Inner, value: ReducedMotion, wake: &dyn Fn()) {
    let reduced = matches!(value, ReducedMotion::ReducedMotion);
    let changed = {
        let mut preferences = inner
            .preferences
            .write()
            .expect("Linux environment preferences");
        if preferences.reduced_motion == Some(reduced) {
            false
        } else {
            preferences.reduced_motion = Some(reduced);
            true
        }
    };
    publish_change(inner, changed, wake);
}

fn update_contrast(inner: &Inner, value: Contrast, wake: &dyn Fn()) {
    let high_contrast = matches!(value, Contrast::High);
    let changed = {
        let mut preferences = inner
            .preferences
            .write()
            .expect("Linux environment preferences");
        if preferences.high_contrast == Some(high_contrast) {
            false
        } else {
            preferences.high_contrast = Some(high_contrast);
            true
        }
    };
    publish_change(inner, changed, wake);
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
    if changed {
        inner.dirty.store(true, Ordering::Release);
        wake();
    }
}

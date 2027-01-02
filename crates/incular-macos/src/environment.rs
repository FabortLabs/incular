use block2::RcBlock;
use incular_platform::{
    PlatformLifecycle, SystemEnvironmentPreferences, canonicalize_system_locales,
};
use objc2::{
    AnyThread, DefinedClass, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidResignActiveNotification, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, NSWorkspaceDidWakeNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    MainThreadMarker, NSCurrentLocaleDidChangeNotification, NSDateFormatter, NSDictionary,
    NSKeyValueChangeKey, NSKeyValueObservingOptions, NSLocale, NSNotification,
    NSNotificationCenter, NSObject, NSObjectNSKeyValueObserverRegistration, NSObjectProtocol,
    NSString,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ptr::NonNull,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone)]
pub(crate) struct MacosEnvironmentState {
    state: Rc<CallbackState>,
    observers: Rc<ObserverLease>,
}

#[derive(Default)]
struct CallbackState {
    settings_dirty: Cell<bool>,
    reader_dirty: Arc<AtomicBool>,
    lifecycle: RefCell<VecDeque<PlatformLifecycle>>,
    active: Cell<bool>,
}

type NotificationObserver = (
    Retained<NSNotificationCenter>,
    Retained<ProtocolObject<dyn NSObjectProtocol>>,
);

#[derive(Default)]
struct ObserverLease {
    state: Rc<CallbackState>,
    observer_tokens: RefCell<Vec<NotificationObserver>>,
    voice_over: RefCell<Option<VoiceOverWatch>>,
    watching: Cell<bool>,
}

impl ObserverLease {
    fn stop(&mut self) {
        self.state.active.set(false);
        self.watching.set(false);
        self.voice_over.get_mut().take();
        let observers = self.observer_tokens.get_mut();
        if observers.is_empty() {
            return;
        }
        // SAFETY: the desktop runner creates and drops platform services on
        // AppKit's main thread. Each observer retains the exact notification
        // center that created it, and removal is synchronous.
        for (center, observer) in observers.drain(..) {
            unsafe { center.removeObserver((*observer).as_ref()) };
        }
    }
}

impl Drop for ObserverLease {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Default for MacosEnvironmentState {
    fn default() -> Self {
        let state = Rc::new(CallbackState::default());
        let observers = Rc::new(ObserverLease {
            state: state.clone(),
            observer_tokens: RefCell::default(),
            voice_over: RefCell::default(),
            watching: Cell::default(),
        });
        Self { state, observers }
    }
}

impl MacosEnvironmentState {
    pub(crate) fn preferences(&self) -> SystemEnvironmentPreferences {
        let locales = canonicalize_system_locales(sys_locale::get_locales());
        let workspace = NSWorkspace::sharedWorkspace();
        SystemEnvironmentPreferences {
            locales: (!locales.is_empty()).then_some(locales),
            reduced_motion: Some(workspace.accessibilityDisplayShouldReduceMotion()),
            high_contrast: Some(workspace.accessibilityDisplayShouldIncreaseContrast()),
            always_use_24_hour_format: uses_24_hour_clock(),
            accessible_navigation: voice_over_available(&workspace)
                .then(|| workspace.isVoiceOverEnabled()),
            invert_colors: Some(workspace.accessibilityDisplayShouldInvertColors()),
            ..SystemEnvironmentPreferences::default()
        }
    }

    /// Flutter's macOS host goes by the application, not by its windows'
    /// keyboard focus.
    pub(crate) fn application_active(&self) -> Option<bool> {
        let mtm = MainThreadMarker::new()?;
        let application = NSApplication::sharedApplication(mtm);
        Some(application.isActive())
    }

    pub(crate) fn start_watch(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if self.observers.watching.replace(true) {
            return;
        }
        self.state.active.set(true);
        let center = NSNotificationCenter::defaultCenter();
        let workspace = NSWorkspace::sharedWorkspace();
        let workspace_center = workspace.notificationCenter();
        *self.observers.voice_over.borrow_mut() =
            VoiceOverWatch::new(&workspace, self.state.reader_dirty.clone(), wake.clone());

        // Locale changes are Foundation notifications and use the default
        // notification center.
        // SAFETY: framework-global notification name constant, read on the
        // AppKit main thread.
        let locale_notification = unsafe { NSCurrentLocaleDidChangeNotification };
        {
            let dirty = Rc::downgrade(&self.state);
            let wake = wake.clone();
            let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
                if let Some(state) = active_state(&dirty) {
                    state.settings_dirty.set(true);
                    wake();
                }
            });
            // SAFETY: watcher installation runs on the AppKit main thread;
            // NSNotificationCenter copies the block and the observer token is
            // stored in self.observers.
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(locale_notification),
                    None,
                    None,
                    &block,
                )
            };
            self.observers
                .observer_tokens
                .borrow_mut()
                .push((center.clone(), observer));
        }

        // Apple requires accessibility-display changes to be observed from
        // NSWorkspace.notificationCenter; registering this name on the default
        // Foundation center silently misses the notification.
        // SAFETY: framework-global notification name constant, read on the
        // AppKit main thread.
        let accessibility_notification =
            unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
        {
            let dirty = Rc::downgrade(&self.state);
            let wake = wake.clone();
            let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
                if let Some(state) = active_state(&dirty) {
                    state.settings_dirty.set(true);
                    wake();
                }
            });
            // SAFETY: watcher installation runs on the AppKit main thread;
            // NSWorkspace's center copies the block and the observer token is
            // stored in self.observers.
            let observer = unsafe {
                workspace_center.addObserverForName_object_queue_usingBlock(
                    Some(accessibility_notification),
                    Some(&workspace),
                    None,
                    &block,
                )
            };
            self.observers
                .observer_tokens
                .borrow_mut()
                .push((workspace_center.clone(), observer));
        }

        // SAFETY: same immutable framework-global lifetime invariant as above.
        let activation_notifications = unsafe {
            [
                NSApplicationDidBecomeActiveNotification,
                NSApplicationDidResignActiveNotification,
            ]
        };
        for name in activation_notifications {
            let state = Rc::downgrade(&self.state);
            let wake = wake.clone();
            let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
                if let Some(state) = active_state(&state) {
                    // Refresh format/accessibility preferences if the OS
                    // changed while the application wasn't active.
                    state.settings_dirty.set(true);
                    wake();
                }
            });
            // SAFETY: watcher installation runs on the AppKit main thread;
            // NSNotificationCenter copies the block and the observer token is
            // stored in self.observers.
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            self.observers
                .observer_tokens
                .borrow_mut()
                .push((center.clone(), observer));
        }

        // System sleep/wake is a genuine runnable-state transition on macOS,
        // unlike Winit's synthetic desktop `resumed` callback. NSWorkspace
        // owns these notifications, so observe them on its notification center.
        // SAFETY: framework-global notification name constants, read on the
        // AppKit main thread.
        let sleep_notifications = unsafe {
            [
                (
                    NSWorkspaceWillSleepNotification,
                    PlatformLifecycle::Suspended,
                ),
                (NSWorkspaceDidWakeNotification, PlatformLifecycle::Resumed),
            ]
        };
        for (name, lifecycle) in sleep_notifications {
            let state = Rc::downgrade(&self.state);
            let wake = wake.clone();
            let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
                if let Some(state) = active_state(&state) {
                    state.lifecycle.borrow_mut().push_back(lifecycle);
                    if lifecycle == PlatformLifecycle::Resumed {
                        state.settings_dirty.set(true);
                    }
                    wake();
                }
            });
            // SAFETY: watcher installation runs on the AppKit main thread;
            // NSWorkspace's center copies the block and the observer token is
            // stored in self.observers.
            let observer = unsafe {
                workspace_center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    Some(&workspace),
                    None,
                    &block,
                )
            };
            self.observers
                .observer_tokens
                .borrow_mut()
                .push((workspace_center.clone(), observer));
        }
    }

    pub(crate) fn take_settings_change(&self) -> bool {
        self.state.settings_dirty.replace(false)
            | self.state.reader_dirty.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn take_lifecycle_events(&self) -> Vec<PlatformLifecycle> {
        self.state.lifecycle.borrow_mut().drain(..).collect()
    }
}

fn active_state(state: &Weak<CallbackState>) -> Option<Rc<CallbackState>> {
    state.upgrade().filter(|state| state.active.get())
}

/// A localized hour-format template follows the user's clock preference.
/// Unquoted ICU hour symbols distinguish the four real hour cycles; literal
/// quoted text cannot turn a 24-hour format into a 12-hour format.
fn uses_24_hour_clock() -> Option<bool> {
    let format = NSDateFormatter::dateFormatFromTemplate_options_locale(
        &NSString::from_str("j"),
        0,
        Some(&NSLocale::currentLocale()),
    )?;
    clock_pattern(&format.to_string())
}

fn clock_pattern(pattern: &str) -> Option<bool> {
    let (mut quoted, mut cycle) = (false, None);
    for character in pattern.chars() {
        if character == '\'' {
            quoted = !quoted;
        } else if !quoted {
            let value = match character {
                'H' | 'k' => Some(true),
                'h' | 'K' => Some(false),
                _ => None,
            };
            if let Some(value) = value {
                if cycle.is_some_and(|old| old != value) {
                    return None;
                }
                cycle = Some(value);
            }
        }
    }
    if quoted { None } else { cycle }
}

fn voice_over_available(workspace: &NSWorkspace) -> bool {
    workspace.respondsToSelector(sel!(isVoiceOverEnabled))
}

struct VoiceOverIvars {
    dirty: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

define_class!(
    // SAFETY: NSObject has no subclass requirements, and the only ivars
    // are thread-safe Rust data. KVO delivery is not assumed to be on the
    // AppKit thread; the actual preference is queried only on that thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = AnyThread]
    #[name = "IncularVoiceOverObserver"]
    #[ivars = VoiceOverIvars]
    struct VoiceOverObserver;

    unsafe impl NSObjectProtocol for VoiceOverObserver {}

    impl VoiceOverObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_change(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut std::ffi::c_void,
        ) {
            if !self.ivars().dirty.swap(true, Ordering::AcqRel) {
                (self.ivars().wake)();
            }
        }
    }
);

/// Apple documents NSWorkspace's voiceOverEnabled property as KVO-observable.
/// Keep the exact observer, subject and key alive until the lease is removed.
struct VoiceOverWatch {
    workspace: Retained<NSWorkspace>,
    observer: Retained<VoiceOverObserver>,
    key: Retained<NSString>,
}

impl VoiceOverWatch {
    fn new(
        workspace: &NSWorkspace,
        dirty: Arc<AtomicBool>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        if !voice_over_available(workspace) {
            return None;
        }
        let this = VoiceOverObserver::alloc().set_ivars(VoiceOverIvars { dirty, wake });
        // SAFETY: NSObject init is valid after the ordinary ivars are installed.
        let observer: Retained<VoiceOverObserver> = unsafe { msg_send![super(this), init] };
        let key = NSString::from_str("voiceOverEnabled");
        // SAFETY: the documented KVO property and this sole observer's
        // null context are paired with removeObserver in Drop.
        unsafe {
            workspace.addObserver_forKeyPath_options_context(
                &observer,
                &key,
                NSKeyValueObservingOptions::New,
                std::ptr::null_mut(),
            );
        }
        Some(Self {
            workspace: workspace.retain(),
            observer,
            key,
        })
    }
}

impl Drop for VoiceOverWatch {
    fn drop(&mut self) {
        // SAFETY: registration was successful and uniquely owned by this
        // lease. Remove it before releasing the observer or subject.
        unsafe {
            self.workspace.removeObserver_forKeyPath_context(
                &self.observer,
                &self.key,
                std::ptr::null_mut(),
            );
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/environment.rs"]
mod tests;

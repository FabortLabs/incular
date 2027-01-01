//! Flutter-compatible application system notifications.

use std::{
    any::Any,
    cell::RefCell,
    rc::{Rc, Weak},
};

use crate::Application;
use incular_assets::root_asset_bundle;
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_image::{
    clear_shared_bundle_image_cache, clear_shared_bundle_live_images,
    clear_shared_memory_image_cache,
};

use incular_platform::{
    FlutterBasicMessageChannel, FlutterInboundMessenger, message_codecs::JsonMessageCodec,
};

const FLUTTER_SYSTEM_CHANNEL: FlutterBasicMessageChannel<JsonMessageCodec> =
    FlutterBasicMessageChannel::new("flutter/system");

#[derive(serde::Deserialize)]
struct SystemNotice {
    #[serde(rename = "type")]
    kind: String,
}

type SystemEventListener<T> = dyn Fn(T);

/// Removes the callback of a system event when dropped.
#[must_use = "retain the subscription to receive the event"]
pub struct SystemEventSubscription {
    _listener: Box<dyn Any>,
}

/// The application's callbacks for one system event.
pub(crate) struct SystemEventObservers<T = ()> {
    listeners: RefCell<Vec<Weak<SystemEventListener<T>>>>,
    /// What a report about a panicking callback says was going on.
    activity: &'static str,
}

impl SystemEventObservers {
    pub(crate) const fn memory_pressure() -> Self {
        Self::new(
            "while dispatching notifications for WidgetsBindingObserver.didHaveMemoryPressure",
        )
    }

    pub(crate) const fn status_bar_tap() -> Self {
        Self::new("handling status bar action")
    }
}

impl SystemEventObservers<bool> {
    pub(crate) const fn system_ui_change() -> Self {
        Self::new("handling a system UI change")
    }
}

impl<T: Copy + 'static> SystemEventObservers<T> {
    const fn new(activity: &'static str) -> Self {
        Self {
            listeners: RefCell::new(Vec::new()),
            activity,
        }
    }

    fn add(&self, callback: impl Fn(T) + 'static) -> SystemEventSubscription {
        let listener: Rc<SystemEventListener<T>> = Rc::new(callback);
        let mut listeners = self.listeners.borrow_mut();
        listeners.retain(|listener| listener.strong_count() != 0);
        listeners.push(Rc::downgrade(&listener));
        SystemEventSubscription {
            _listener: Box::new(listener),
        }
    }

    fn notify(&self, event: T) {
        let snapshot: Vec<_> = {
            let mut listeners = self.listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() != 0);
            listeners.iter().filter_map(Weak::upgrade).collect()
        };
        // Snapshot registrations so callbacks may register or drop observers
        // without delaying the underlying host event or borrowing the list.
        for callback in snapshot {
            if let Err(payload) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(event)))
            {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("system event observer panicked");
                FlutterError::report_error(
                    &FlutterErrorDetails::new(message)
                        .library("widgets library")
                        .context(ErrorDescription::new(self.activity)),
                );
            }
        }
    }
}

impl Application {
    /// Observes memory warnings after retained asset caches are trimmed.
    pub fn observe_memory_pressure(
        &self,
        listener: impl Fn() + 'static,
    ) -> SystemEventSubscription {
        self.memory_pressure_observers.add(move |()| listener())
    }

    /// Drops cached root asset strings and structured values on a host
    /// memory warning, and frees retained decoded bundle and memory images. Handles
    /// still used by mounted widgets remain valid.
    pub fn handle_memory_pressure(&self) {
        root_asset_bundle().clear();
        incular_image::NetworkImageLoader::release_shared_memory();
        self.pressure_ui_cache();
        self.memory_pressure_observers.notify(());
    }

    /// Observes taps on the iOS status bar, which should scroll the page to
    /// its top (Flutter's `WidgetsBindingObserver.handleStatusBarTap`). Only
    /// one scroll view should answer. No other platform sends this.
    pub fn observe_status_bar_tap(&self, listener: impl Fn() + 'static) -> SystemEventSubscription {
        self.status_bar_tap_observers.add(move |()| listener())
    }

    /// Reports a tap on the status bar from the host.
    pub fn handle_status_bar_tap(&self) {
        self.status_bar_tap_observers.notify(());
    }

    /// Observes the user bringing a phone's system bars back, and the bars
    /// hiding again (Flutter's `SystemChrome.setSystemUIChangeCallback`). The
    /// listener gets whether the bars are visible. Only Android sends this.
    pub fn observe_system_ui_change(
        &self,
        listener: impl Fn(bool) + 'static,
    ) -> SystemEventSubscription {
        self.system_ui_change_observers.add(listener)
    }

    /// Reports from the host whether the system bars are visible.
    pub fn handle_system_ui_change(&self, visible: bool) {
        self.system_ui_change_observers.notify(visible);
    }

    /// Evicts a replaced root-bundle asset and clears both retained and
    /// live decoded-image tracking, as Flutter's painting binding does.
    /// Mounted consumers keep their existing handles until they resolve again.
    pub fn evict_asset(&self, asset: &str) {
        root_asset_bundle().evict(asset);
        clear_shared_bundle_image_cache();
        clear_shared_memory_image_cache();
        clear_shared_bundle_live_images();
    }

    /// Installs the optional Flutter system channel on an existing local
    /// messenger. Earlier packets drain on the messenger's microtask queue,
    /// after the application and its observers have been initialized.
    ///
    /// The messenger does not own the application. Deliver packets outside
    /// a mutable application borrow, as with the Flutter text-input adapter.
    pub fn bind_flutter_system_channel(
        application: &Rc<RefCell<Self>>,
        inbound: &FlutterInboundMessenger,
    ) {
        let application = Rc::downgrade(application);
        FLUTTER_SYSTEM_CHANNEL.set_message_handler(inbound, move |message, reply| {
            if let Some(kind) = message.get("type").and_then(serde_json::Value::as_str)
                && let Some(application) = application.upgrade()
                && let Ok(application) = application.try_borrow()
            {
                application.handle_system_notice(kind);
            }
            let _ = reply(serde_json::Value::Null);
        });
    }

    /// Handles the Flutter-compatible JSON system notifications for memory
    /// pressure and platform font changes. Unknown channels, kinds and
    /// malformed data can be handled by the caller.
    pub fn handle_system_message(&self, channel: &str, payload: &[u8]) -> bool {
        if channel != FLUTTER_SYSTEM_CHANNEL.name() {
            return false;
        }
        let Ok(notice) = serde_json::from_slice::<SystemNotice>(payload) else {
            return false;
        };
        self.handle_system_notice(&notice.kind)
    }

    fn handle_system_notice(&self, kind: &str) -> bool {
        match kind {
            "memoryPressure" => self.handle_memory_pressure(),
            "fontsChange" => {
                incular_text::TextEngine::notify_system_fonts_changed();
                // Flutter's BannerPainter listens for paint synchronously,
                // unlike its paragraph/editable layout listeners. A window
                // currently executing a frame is temporarily taken from the
                // registry; its queued font refresh also dirties its painters.
                if let Ok(mut registry) = self.registry.try_borrow_mut() {
                    for record in registry
                        .slots
                        .iter_mut()
                        .filter_map(|slot| slot.record.as_mut())
                    {
                        record.runtime.tree.notify_system_font_painters();
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

//! Flutter-compatible application system notifications.

use std::{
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

type MemoryPressureListener = dyn Fn();

/// Removes the memory-pressure callback when dropped.
#[must_use = "retain the subscription to receive memory-pressure events"]
pub struct MemoryPressureSubscription {
    _listener: Rc<MemoryPressureListener>,
}

#[derive(Default)]
pub(crate) struct MemoryPressureObservers {
    listeners: RefCell<Vec<Weak<MemoryPressureListener>>>,
}

impl MemoryPressureObservers {
    fn add(&self, callback: impl Fn() + 'static) -> MemoryPressureSubscription {
        let listener: Rc<MemoryPressureListener> = Rc::new(callback);
        let mut listeners = self.listeners.borrow_mut();
        listeners.retain(|listener| listener.strong_count() != 0);
        listeners.push(Rc::downgrade(&listener));
        MemoryPressureSubscription {
            _listener: listener,
        }
    }

    fn notify(&self) {
        let snapshot: Vec<_> = {
            let mut listeners = self.listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() != 0);
            listeners.iter().filter_map(Weak::upgrade).collect()
        };
        // Snapshot registrations so callbacks may register or drop observers
        // without delaying the underlying host event or borrowing the list.
        for callback in snapshot {
            if let Err(payload) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback()))
            {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("memory-pressure observer panicked");
                FlutterError::report_error(
                    &FlutterErrorDetails::new(message)
                        .library("widgets library")
                        .context(ErrorDescription::new(
                            "while dispatching notifications for WidgetsBindingObserver.didHaveMemoryPressure",
                        )),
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
    ) -> MemoryPressureSubscription {
        self.memory_pressure_observers.add(listener)
    }

    /// Drops cached root asset strings and structured values on a host
    /// memory warning, and frees retained decoded bundle and memory images. Handles
    /// still used by mounted widgets remain valid.
    pub fn handle_memory_pressure(&self) {
        root_asset_bundle().clear();
        clear_shared_bundle_image_cache();
        clear_shared_memory_image_cache();
        self.memory_pressure_observers.notify();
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

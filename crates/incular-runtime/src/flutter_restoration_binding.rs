//! Optional Flutter-compatible binary restoration at the runtime frame boundary.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use incular_animation::scheduler::{add_post_frame_callback, has_scheduled_frame};
use incular_platform::{FlutterRestorationChannel, FlutterRestorationError};

type Outbound = dyn Fn(Result<Vec<u8>, FlutterRestorationError>);

struct Binding {
    channel: FlutterRestorationChannel,
    outgoing: Box<Outbound>,
    flush_epoch: Cell<u64>,
    replacement_epoch: Cell<u64>,
}

fn advance(epoch: &Cell<u64>) -> u64 {
    let next = epoch.get().wrapping_add(1);
    epoch.set(next);
    next
}

impl Binding {
    fn emit(&self) {
        // A callback queued before an immediate flush must not consume
        // newer writes before their own scheduled serialization point.
        advance(&self.flush_epoch);
        match self.channel.take_put_payload() {
            Ok(Some(payload)) => (self.outgoing)(Ok(payload)),
            Ok(None) => (),
            Err(error) => (self.outgoing)(Err(error)),
        }
    }

    fn queue_flush(binding: &Weak<Self>) {
        if let Some(current) = binding.upgrade() {
            let epoch = advance(&current.flush_epoch);
            let binding = binding.clone();
            add_post_frame_callback(move |_| {
                if let Some(current) = binding.upgrade()
                    && current.flush_epoch.get() == epoch
                {
                    current.emit();
                }
            });
        }
    }

    fn queue_replacement_end(binding: &Weak<Self>) {
        if let Some(current) = binding.upgrade() {
            let epoch = advance(&current.replacement_epoch);
            if current.channel.is_replacing() {
                let binding = binding.clone();
                add_post_frame_callback(move |_| {
                    if let Some(current) = binding.upgrade()
                        && current.replacement_epoch.get() == epoch
                    {
                        current.channel.finish_frame();
                    }
                });
            }
        }
    }
}

/// Opt-in binary restoration bound to Incular's scheduler. The embedder
/// dispatches engine traffic through `channel()`; the callback receives
/// outbound `put` packets and encoding errors. No frame is requested by
/// a restoration write.
pub struct FlutterRestorationBinding(Rc<Binding>);

impl FlutterRestorationBinding {
    #[must_use]
    pub fn new(outgoing: impl Fn(Result<Vec<u8>, FlutterRestorationError>) + 'static) -> Self {
        Self(Rc::new_cyclic(|binding| {
            let channel = FlutterRestorationChannel::with_dirty_notifier({
                let binding = binding.clone();
                move || Binding::queue_flush(&binding)
            });
            channel.on_root_changed({
                let binding = binding.clone();
                move || Binding::queue_replacement_end(&binding)
            });
            Binding {
                channel,
                outgoing: Box::new(outgoing),
                flush_epoch: Cell::new(0),
                replacement_epoch: Cell::new(0),
            }
        }))
    }

    #[must_use]
    pub fn channel(&self) -> &FlutterRestorationChannel {
        &self.0.channel
    }

    /// Publishes pending data immediately if no frame is scheduled. Otherwise
    /// the registered post-frame callback sends it after that frame.
    pub fn flush_data(&self) {
        if !has_scheduled_frame() {
            self.0.emit();
        }
    }
}

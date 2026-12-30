use incular_platform::device::{DeviceError, DeviceEventSender};
use std::sync::{Arc, OnceLock};

/// A [`DeviceEventSender`] that several threads use. One of them may end the
/// stream while another still sends.
pub(crate) struct EventSink<T>(Arc<Shared<T>>);

struct Shared<T> {
    /// `None` only while this is dropped.
    sender: Option<DeviceEventSender<T>>,
    error: OnceLock<DeviceError>,
}

impl<T> EventSink<T> {
    pub(crate) fn new(sender: DeviceEventSender<T>) -> Self {
        Self(Arc::new(Shared {
            sender: Some(sender),
            error: OnceLock::new(),
        }))
    }

    pub(crate) fn send(&self, event: T) {
        if let Some(sender) = &self.0.sender {
            sender.send(event);
        }
    }

    /// Ends the stream with `error` once the other clones are dropped too.
    pub(crate) fn fail(self, error: DeviceError) {
        // The first error counts.
        let _ = self.0.error.set(error);
    }
}

impl<T> Clone for EventSink<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Drop for Shared<T> {
    fn drop(&mut self) {
        if let (Some(sender), Some(error)) = (self.sender.take(), self.error.take()) {
            sender.fail(error);
        }
    }
}

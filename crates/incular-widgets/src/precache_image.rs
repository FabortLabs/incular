use std::{cell::RefCell, convert::Infallible, rc::Rc};

use futures_channel::oneshot;
use incular_animation::scheduler::{Priority, add_post_frame_callback, schedule_async_task};
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails, Size};
use incular_image::{
    ImageError, ImageErrorListener, ImageLoadState, ImageProvider, ImageStreamListener,
    ImageStreamSubscription,
};

use crate::{BuildContext, UiFuture, provider_image::local_image_configuration};

struct PrecacheLease {
    settled: RefCell<Option<oneshot::Sender<()>>>,
    subscription: RefCell<Option<ImageStreamSubscription>>,
}

impl PrecacheLease {
    fn settle(&self) -> bool {
        let sender = self.settled.borrow_mut().take();
        if let Some(sender) = sender {
            let _ = sender.send(());
            true
        } else {
            false
        }
    }

    fn release(&self) {
        let subscription = self.subscription.borrow_mut().take();
        drop(subscription);
    }
}

fn report_error(on_error: Option<&ImageErrorListener>, error: ImageError, stack: Option<Rc<str>>) {
    if let Some(callback) = on_error {
        callback(error, stack);
    } else {
        let details = FlutterErrorDetails::new(error.to_string())
            .library("image resource service")
            .context(ErrorDescription::new("image failed to precache"))
            .silent(true);
        FlutterError::report_error(&match stack {
            Some(stack) => details.stack(&*stack),
            None => details,
        });
    }
}

/// Resolves an image in the local configuration before mounting it.
/// The future completes on the first frame or first failure. A successful
/// resolution stays live until the end of the next frame, giving a
/// mounted image time to join the same stream. This does not schedule a
/// new frame. Failure releases the listener immediately; an error callback
/// receives the original typed error and its stack trace, if there is one;
/// otherwise the framework reports them.
#[must_use]
pub fn precache_image(
    provider: impl ImageProvider,
    context: &BuildContext<'_>,
    size: Option<Size>,
    on_error: Option<ImageErrorListener>,
) -> UiFuture<(), Infallible> {
    let configuration = local_image_configuration(context, size);
    let stream = provider.resolve(&configuration);
    let (future, completer) = UiFuture::pending();
    if let ImageLoadState::Failed(error) = stream.untracked_state() {
        completer.complete(());
        report_error(on_error.as_ref(), error, stream.error_stack());
        return future;
    }

    let (send, receive) = oneshot::channel();
    let lease = Rc::new(PrecacheLease {
        settled: RefCell::new(Some(send)),
        subscription: RefCell::new(None),
    });
    let completer = Rc::new(completer);
    let success = Rc::downgrade(&lease);
    let failure = success.clone();
    let done = completer.clone();
    let listener = ImageStreamListener::new(Rc::new(move |image, _| {
        let Some(lease) = success.upgrade().filter(|lease| lease.settle()) else {
            return;
        };
        add_post_frame_callback(move |_| {
            drop(image);
            lease.release();
        });
        done.complete(());
    }))
    .on_error(Rc::new(move |error, stack| {
        let Some(lease) = failure.upgrade().filter(|lease| lease.settle()) else {
            return;
        };
        lease.release();
        completer.complete(());
        report_error(on_error.as_ref(), error, stack);
    }));

    let subscription = stream.listen(listener);
    lease.subscription.replace(Some(subscription));
    if lease.settled.borrow().is_some() {
        // The scheduler roots the pending operation even if the caller drops
        // its future. Callbacks are weak so they cannot own the lease forever.
        drop(schedule_async_task(
            move || async move {
                let _ = receive.await;
                drop(lease);
            },
            Priority::ANIMATION,
        ));
    }
    future
}

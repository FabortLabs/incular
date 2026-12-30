//! Permission requests reach the installed host, and its answers the caller.

use incular_platform::{
    device::{DeviceError, DeviceFuture},
    permissions::{self, Permission, PermissionRequest, PermissionStatus, install_host},
};
use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
};

fn poll<T>(future: &mut DeviceFuture<T>) -> Poll<Result<T, DeviceError>> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

/// One test, because the host belongs to the whole process.
#[test]
fn requests_reach_the_host_from_any_thread_and_start_at_once() {
    // Queues what it is asked, like a shell with a main thread.
    let (sender, asked) = mpsc::channel();
    install_host(move |request| sender.send(request).expect("the test listens"));

    let mut status = permissions::status(Permission::Camera);
    let Ok(PermissionRequest::Status { permission, reply }) = asked.try_recv() else {
        panic!("a status check starts before it is polled");
    };
    assert_eq!(permission, Permission::Camera);
    assert_eq!(poll(&mut status), Poll::Pending);
    reply.send(Ok(PermissionStatus::Limited));
    assert_eq!(
        poll(&mut status),
        Poll::Ready(Ok(PermissionStatus::Limited))
    );

    let mut request = std::thread::spawn(|| permissions::request(Permission::Location))
        .join()
        .unwrap();
    let Ok(PermissionRequest::Prompt { permission, reply }) = asked.try_recv() else {
        panic!("a request asks for a prompt");
    };
    assert_eq!(permission, Permission::Location);
    reply.send(Err(DeviceError::Unavailable));
    assert_eq!(
        poll(&mut request),
        Poll::Ready(Err(DeviceError::Unavailable))
    );

    let mut opened = permissions::open_settings(Permission::Notifications);
    let Ok(PermissionRequest::OpenSettings { permission, reply }) = asked.try_recv() else {
        panic!("the settings open on request");
    };
    assert_eq!(permission, Permission::Notifications);
    reply.send(Ok(()));
    assert_eq!(poll(&mut opened), Poll::Ready(Ok(())));

    // A later host takes over.
    install_host(|request| {
        if let PermissionRequest::Status { reply, .. } = request {
            reply.send(Ok(PermissionStatus::NotRequired));
        }
    });
    let mut status = permissions::status(Permission::Camera);
    assert_eq!(
        poll(&mut status),
        Poll::Ready(Ok(PermissionStatus::NotRequired))
    );
    // It drops the requests it does not know.
    let mut request = permissions::request(Permission::Camera);
    assert_eq!(poll(&mut request), Poll::Ready(Err(DeviceError::Stopped)));
}

#[test]
fn an_answer_wakes_its_caller_once() {
    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let count = Arc::new(Count(AtomicUsize::new(0)));
    let waker = Waker::from(count.clone());
    let (reply, future) = DeviceFuture::channel();
    let mut future = pin!(future);
    assert!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    reply.send(Ok(7));
    assert_eq!(count.0.load(Ordering::Relaxed), 1);
    assert_eq!(
        future.poll(&mut Context::from_waker(&waker)),
        Poll::Ready(Ok(7))
    );
}

#[test]
fn a_host_sees_that_the_caller_left() {
    let (reply, future) = DeviceFuture::<()>::channel();
    assert!(!reply.is_abandoned());
    drop(future);
    assert!(reply.is_abandoned());
}

#[test]
fn an_app_goes_on_unless_the_user_or_system_refused() {
    for (status, allowed) in [
        (PermissionStatus::Granted, true),
        (PermissionStatus::Limited, true),
        (PermissionStatus::NotRequired, true),
        (PermissionStatus::NotDetermined, false),
        (PermissionStatus::Restricted, false),
        (
            PermissionStatus::Denied {
                can_ask_again: true,
            },
            false,
        ),
    ] {
        assert_eq!(status.is_allowed(), allowed, "{status:?}");
    }
}

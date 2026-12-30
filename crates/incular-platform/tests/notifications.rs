//! A notification waits for the user's permission, calls keep their order, and
//! what the user does comes back.

use incular_platform::{
    CapabilitySupport,
    device::{
        BackgroundWork, DeviceError, DeviceEvents, DeviceFuture, DeviceReply, FakeHost,
        install_background,
    },
    notifications::{
        self, Capabilities, DeclaredApp, Notification, NotificationHost, NotificationRequest,
        Response,
    },
    permissions::{self, Permission, PermissionRequest, PermissionStatus},
};
use std::{
    future::Future,
    pin::pin,
    sync::{Arc, Mutex, mpsc},
    task::{Context, Poll, Waker},
    time::{Duration, SystemTime},
};

fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

fn answer<T>(future: &mut DeviceFuture<T>) -> Option<Result<T, DeviceError>> {
    match poll(future) {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}

fn next(responses: &mut DeviceEvents<Response>) -> Option<Response> {
    match poll(responses.try_next()) {
        Poll::Ready(response) => response.expect("the application runs"),
        Poll::Pending => None,
    }
}

/// Passes on what would reach the system.
fn fake() -> (FakeHost, mpsc::Receiver<Notification>) {
    let (sender, shown) = mpsc::channel();
    let fake = notifications::fake(move |request| {
        if let NotificationRequest::Show {
            notification,
            reply,
        } = request
        {
            sender.send(notification).expect("the test listens");
            reply.send(Ok(()));
        }
    });
    (fake, shown)
}

#[test]
fn a_notification_reaches_the_system_without_what_none_can_show() {
    let (_fake, shown) = fake();
    let past = SystemTime::now() - Duration::from_secs(60);
    let mut call = Notification::new("Tea\u{0} is ready")
        .body("One\nTwo\u{7}")
        .at(past)
        .show();
    assert_eq!(answer(&mut call), Some(Ok(())));
    let notification = shown.try_recv().expect("shown");
    assert_eq!(notification.title, "Tea is ready");
    assert_eq!(notification.body, "One\nTwo");
    assert_eq!(notification.at, None, "a time that has passed is now");

    drop(Notification::new("a").after(Duration::MAX).show());
    let later = shown.try_recv().expect("shown");
    assert!(later.at.is_some());
    assert_ne!(notification.id, later.id, "each has a name of its own");
}

#[test]
fn mistakes_do_not_reach_the_system() {
    let (_fake, shown) = fake();
    let new = || Notification::new("Tea");
    for wrong in [
        new().id(""),
        new().action("", "Open"),
        new().action("a\nb", "Open"),
        new().link("today"),
        new().link("file:///etc/passwd"),
        new().link("javascript:alert(1)"),
    ] {
        let message = format!("{wrong:?}");
        assert!(
            matches!(
                answer(&mut wrong.show()),
                Some(Err(DeviceError::Platform { .. }))
            ),
            "{message}"
        );
    }
    assert_eq!(shown.try_iter().count(), 0);
}

#[test]
fn only_a_tap_follows_the_link() {
    let notification = Notification::new("Tea")
        .id("tea")
        .data("green")
        .link("tea://ready")
        .action("longer", "Steep longer");
    let tap = notification.response(None);
    assert_eq!(tap.link.as_deref(), Some("tea://ready"));
    let pressed = notification.response(Some(&notification.actions[0]));
    assert_eq!(pressed.action.as_deref(), Some("longer"));
    assert_eq!(pressed.link, None);
    for response in [tap, pressed] {
        assert_eq!(response.data.as_deref(), Some("green"));
        assert_eq!(Response::from_json(&response.to_json()), Some(response));
    }
    // Android writes no `null`s.
    assert_eq!(
        Response::from_json(r#"{"id":"tea"}"#),
        Some(Response::tap("tea"))
    );
    assert_eq!(Response::from_json("tea"), None);
}

#[test]
fn an_app_is_declared_with_its_name() {
    let app = DeclaredApp::parse("com.example.tea Tea Timer").expect("an app");
    assert_eq!((app.id(), app.name()), ("com.example.tea", "Tea Timer"));
    for incomplete in ["", "com.example.tea", "com.example.tea ", " Tea"] {
        assert_eq!(DeclaredApp::parse(incomplete), None, "{incomplete:?}");
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn add(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl NotificationHost for Log {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        self.add(format!("show {}", notification.id));
        reply.send(Ok(()));
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        self.add(format!("cancel {}", id.as_deref().unwrap_or("all")));
        reply.send(Ok(()));
    }
}

/// One test, because the host and its listeners belong to the whole process.
#[test]
fn calls_wait_for_permission_in_their_order_and_responses_for_a_listener() {
    let (sender, tasks) = mpsc::channel();
    install_background(move |task| sender.send(task).expect("the test listens"));
    let (sender, prompts) = mpsc::channel();
    let status = Arc::new(Mutex::new(PermissionStatus::NotDetermined));
    let known = status.clone();
    let _permissions = permissions::fake(move |request| match request {
        PermissionRequest::Prompt { reply, .. } => sender.send(reply).expect("the test listens"),
        request => request.answer(*known.lock().unwrap()),
    });

    let supported = CapabilitySupport::Supported;
    let system = Log::default();
    notifications::deliver(&Response::tap("launch"));
    notifications::install_host(
        Capabilities::new(supported).schedule(CapabilitySupport::Unsupported),
        system.clone(),
    );
    assert_eq!(notifications::capabilities().show, supported);

    let mut show = Notification::new("Tea").id("tea").show();
    let mut cancel = notifications::cancel("tea");
    let Ok(BackgroundWork::Future(mut task)) = tasks.try_recv() else {
        panic!("one task makes the calls");
    };
    let mut turn = || {
        let _ = task.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    };
    turn();
    let prompt = prompts.try_recv().expect("the user is asked");
    assert_eq!(system.take(), [""; 0], "and has not decided");
    *status.lock().unwrap() = PermissionStatus::Granted;
    prompt.send(Ok(PermissionStatus::Granted));
    turn();
    assert_eq!(system.take(), ["show tea", "cancel tea"]);
    assert_eq!(answer(&mut show), Some(Ok(())));
    assert_eq!(answer(&mut cancel), Some(Ok(())));
    assert!(tasks.try_recv().is_err());

    let run = |mut call: DeviceFuture<()>| {
        let Ok(BackgroundWork::Future(mut task)) = tasks.try_recv() else {
            panic!("another task makes later calls");
        };
        let _ = task.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        answer(&mut call).expect("answered")
    };
    let later = Notification::new("Tea").after(Duration::from_secs(60));
    assert_eq!(run(later.show()), Err(DeviceError::Unsupported));
    *status.lock().unwrap() = PermissionStatus::Denied {
        can_ask_again: false,
    };
    assert_eq!(
        run(Notification::new("Tea").show()),
        Err(DeviceError::PermissionDenied {
            permission: Permission::Notifications,
            can_ask_again: false
        })
    );
    assert_eq!(run(notifications::cancel_all()), Ok(()));
    assert_eq!(system.take(), ["cancel all"]);

    let mut responses = notifications::responses();
    assert_eq!(next(&mut responses), Some(Response::tap("launch")));
    let (sender, opened) = mpsc::channel();
    notifications::install_opener(move |link| {
        let link = link.map(|link| link.to_string());
        sender.send(link).expect("the test listens");
    });
    assert_eq!(opened.try_recv(), Ok(None), "waited for the opener");
    let tap = Notification::new("Tea")
        .id("tea")
        .link("tea://ready")
        .response(None);
    notifications::deliver(&tap);
    assert_eq!(opened.try_recv(), Ok(Some("tea://ready".into())));
    assert_eq!(next(&mut responses), Some(tap));
}

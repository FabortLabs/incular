//! What an app sees of updates, with a fake in place of the feed and the
//! system.

use incular_updater::{self as updates, Progress, Started, Update, UpdateError, UpdateRequest};
use std::{
    future::Future,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn an_app_finds_and_installs_an_update() {
    async fn update() -> Result<Vec<f32>, UpdateError> {
        let Some(update) = updates::check().await? else {
            return Ok(Vec::new());
        };
        assert_eq!((update.version(), update.notes()), ("2.0.0", "Faster."));
        let mut installation = update.install();
        let mut seen = Vec::new();
        while let Some(progress) = installation.progress().await {
            seen.push(progress.fraction());
        }
        installation.await?;
        updates::restart();
        Ok(seen)
    }

    let (sender, restarts) = mpsc::channel();
    let _fake = updates::fake(move |request| match request {
        UpdateRequest::Check { reply } => {
            reply.send(Ok(Some(Update::new("2.0.0", "Faster.", 200))));
        }
        UpdateRequest::Install { update, reply } => {
            reply.progress(Progress {
                downloaded: 50,
                total: update.size(),
            });
            reply.send(Ok(()));
        }
        UpdateRequest::Restart => sender.send(()).expect("the test listens"),
        other => panic!("{other:?}"),
    });
    assert_eq!(poll(update()), Poll::Ready(Ok(vec![0.25])));
    assert_eq!(restarts.try_recv(), Ok(()));
}

#[test]
fn giving_up_an_installation_reaches_it() {
    let (sender, installations) = mpsc::channel();
    let _fake = updates::fake(move |request| {
        if let UpdateRequest::Install { reply, .. } = request {
            sender.send(reply).expect("the test listens");
        }
    });
    let mut installation = Update::new("2.0.0", "", 1).install();
    let reply = installations.try_recv().expect("it starts with the call");
    assert_eq!(poll(&mut installation), Poll::Pending);
    assert!(!reply.is_abandoned());
    drop(installation);
    assert!(reply.is_abandoned());
}

#[test]
fn a_build_without_a_package_is_nobodys_to_update() {
    use incular_updater::UpdatedBy;
    assert_eq!(updates::updated_by(), UpdatedBy::Nobody);
    assert_eq!(updates::start(), Started::Normally);
    assert_eq!(updates::current_version(), None);
    updates::confirm();
    assert_eq!(Progress::default().fraction(), 0.);
}

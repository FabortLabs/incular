//! Shortcuts reach the host checked, and the badge and the review prompt as they
//! are.

use incular_platform::{
    CapabilitySupport,
    badge::{self, BadgeRequest},
    device::{DeviceError, DeviceFuture},
    icon_shortcuts::{self, IconShortcutRequest, Item, Shortcut},
    store_review::{self, StoreReviewRequest},
};
use std::{
    future::Future,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

fn now<T>(future: DeviceFuture<T>) -> Result<T, DeviceError> {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the host answered already"),
    }
}

fn pairs(items: &[Item]) -> Vec<(&str, &str)> {
    let pairs = items.iter();
    pairs
        .map(|item| (item.title.as_str(), item.link.as_str()))
        .collect()
}

#[test]
fn shortcuts_reach_the_host_checked() {
    let (sender, lists) = mpsc::channel();
    let _shortcuts = icon_shortcuts::fake(move |request| match request {
        IconShortcutRequest::Set { items, reply } => {
            sender.send(items).expect("the test listens");
            reply.send(Ok(()));
        }
        IconShortcutRequest::Capabilities { reply } => reply.send(Ok(
            icon_shortcuts::Capabilities::new(CapabilitySupport::Supported),
        )),
    });
    assert!(icon_shortcuts::capabilities().set.is_supported());
    let set = |title: &str, link: &str| now(icon_shortcuts::set([Shortcut::new(title, link)]));

    assert_eq!(set("New note", "notes://new?in=a b"), Ok(()));
    let list = lists.try_recv().expect("the host got it");
    assert_eq!(pairs(&list), [("New note", "notes://new?in=a%20b")]);
    assert_eq!(now(icon_shortcuts::set([])), Ok(()));
    assert!(lists.try_recv().expect("an empty list clears").is_empty());

    let refused = set("Run", "javascript:alert(1)");
    assert_eq!(refused, Err(DeviceError::Unsupported));
    for (title, link) in [
        (" ", "notes://new"),
        ("A\nB", "notes://new"),
        ("New", "new"),
    ] {
        let refused = set(title, link);
        assert!(
            matches!(refused, Err(DeviceError::Platform { .. })),
            "{refused:?}"
        );
    }
    assert!(lists.try_recv().is_err(), "the host hears of none of these");
}

#[test]
fn declared_shortcuts_are_read_back() {
    let declared = "notes://new?a=1 New note\nfile:///etc No\nnotes:home Home\nbroken";
    assert_eq!(
        pairs(&Item::parse_declared(declared)),
        [("New note", "notes://new?a=1"), ("Home", "notes:home")]
    );
    assert!(Item::parse_declared("").is_empty());
}

#[test]
fn the_badge_and_the_review_prompt_reach_the_host() {
    let _badge = badge::fake(|request| match request {
        BadgeRequest::Set { number: 3, reply } => reply.send(Ok(())),
        BadgeRequest::Set { reply, .. } => reply.send(Err(DeviceError::Unavailable)),
        BadgeRequest::Capabilities { reply } => {
            reply.send(Ok(badge::Capabilities::new(CapabilitySupport::Supported)));
        }
    });
    assert!(badge::capabilities().number.is_supported());
    assert_eq!(now(badge::set(3)), Ok(()));
    assert_eq!(now(badge::set(0)), Err(DeviceError::Unavailable));

    let _store = store_review::fake(|request| match request {
        StoreReviewRequest::Request { reply } => reply.send(Ok(())),
        StoreReviewRequest::Capabilities { reply } => {
            let unsupported = CapabilitySupport::Unsupported;
            reply.send(Ok(store_review::Capabilities::new(unsupported)));
        }
    });
    assert!(!store_review::capabilities().request.is_supported());
    assert_eq!(now(store_review::request()), Ok(()));
}

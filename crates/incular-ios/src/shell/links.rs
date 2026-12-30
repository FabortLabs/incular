//! Links that open the app, which UIKit hands to its scene, and the addresses
//! the app opens.

use super::with_shell;
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
    links::{Capabilities, Url, install_host, to_rfc3986},
};
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSSet, NSString, NSURL, NSUserActivity,
    NSUserActivityTypeBrowsingWeb,
};
use objc2_ui_kit::{UIApplication, UIOpenURLContext};
use std::cell::Cell;

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        post_to_ui_thread(move || open(&NSString::from_str(&to_rfc3986(&url)), reply));
    });
}

/// Opens an address outside the app. On the main thread.
pub(super) fn open(address: &NSString, reply: DeviceReply<()>) {
    let (Some(mtm), Some(url)) = (MainThreadMarker::new(), NSURL::URLWithString(address)) else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let reply = Cell::new(Some(reply));
    let done = RcBlock::new(move |opened: Bool| {
        if let Some(reply) = reply.take() {
            reply.send(if opened.as_bool() {
                Ok(())
            } else {
                Err(DeviceError::Unavailable)
            });
        }
    });
    // SAFETY: the options are empty, and UIKit calls the block once.
    unsafe {
        UIApplication::sharedApplication(mtm).openURL_options_completionHandler(
            &url,
            &NSDictionary::new(),
            Some(&done),
        );
    }
}

/// Follows addresses with a scheme of the app's own.
pub(super) fn follow(contexts: &NSSet<UIOpenURLContext>) {
    follow_urls(contexts.iter().map(|context| context.URL()));
}

/// Follows a web address of one of the app's domains, if `activity` is one.
pub(super) fn follow_activity(activity: &NSUserActivity) {
    // SAFETY: a constant string of Foundation.
    let web = unsafe { NSUserActivityTypeBrowsingWeb };
    if *activity.activityType() == *web {
        follow_urls(activity.webpageURL());
    }
}

/// Leaves files out: they need more than their address to be read.
fn follow_urls(urls: impl IntoIterator<Item = Retained<NSURL>>) {
    let links: Vec<_> = urls
        .into_iter()
        .filter(|url| !url.isFileURL())
        .filter_map(|url| Url::parse(&url.absoluteString()?.to_string()).ok())
        .collect();
    with_shell(|shell| shell.engine.open_links(links));
}

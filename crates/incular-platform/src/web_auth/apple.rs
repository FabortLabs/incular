//! Apple system authentication session shared by the two native shells.
use super::{Outcome, Session, TIMEOUT};
use crate::{
    device::{DeviceError, post_to_ui_thread, sleep, spawn},
    links::to_rfc3986,
};
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_authentication_services::{
    ASWebAuthenticationPresentationContextProviding, ASWebAuthenticationSession,
    ASWebAuthenticationSessionCallback, ASWebAuthenticationSessionErrorCode,
    ASWebAuthenticationSessionErrorDomain,
};
use objc2_foundation::{MainThreadMarker, NSError, NSString, NSURL};
use std::{cell::RefCell, time::Duration};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularWebAuthPresentation"]
    #[ivars = Retained<NSObject>]
    struct Presentation;
    unsafe impl NSObjectProtocol for Presentation {}
    unsafe impl ASWebAuthenticationPresentationContextProviding for Presentation {
        #[cfg(target_os = "macos")]
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn anchor(&self, _session: &ASWebAuthenticationSession) -> Retained<NSObject> {
            self.ivars().clone()
        }
    }
    #[cfg(target_os = "ios")]
    impl Presentation {
        // AuthenticationServices' generated iOS protocol omits this UIKit
        // selector; the actual Apple protocol requires it on both systems.
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn anchor(&self, _session: &ASWebAuthenticationSession) -> Retained<NSObject> {
            self.ivars().clone()
        }
    }
);

struct Active {
    task: Session,
    native: Retained<ASWebAuthenticationSession>,
    _provider: Retained<Presentation>,
}
thread_local! { static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) }; }

fn cleanup(task: &Session) {
    let old = ACTIVE.with_borrow_mut(|active| {
        if active
            .as_ref()
            .is_some_and(|current| current.task.same_session(task))
        {
            active.take()
        } else {
            None
        }
    });
    if let Some(old) = old {
        // SAFETY: on the main thread; retaining the provider keeps its anchor
        // alive until the native session is cancelled.
        unsafe { old.native.cancel() };
    }
}

/// Opens a native session using the shell's presenting window, on main thread.
pub fn open(task: Session, anchor: Retained<NSObject>, mtm: MainThreadMarker) {
    if task.is_finished() {
        return;
    }
    let previous = ACTIVE.with_borrow(|active| active.as_ref().map(|old| old.task.clone()));
    if let Some(previous) = previous {
        cleanup(&previous);
    }
    let request = task.request();
    let redirect = request.redirect();
    if redirect.scheme() == "http" || (redirect.scheme() == "https" && redirect.port().is_some()) {
        task.finish(Err(DeviceError::Unsupported));
        return;
    }
    let Some(url) = NSURL::URLWithString(&NSString::from_str(&to_rfc3986(request.url()))) else {
        task.finish(Err(DeviceError::Unavailable));
        return;
    };
    let provider: Retained<Presentation> = {
        let this = Presentation::alloc(mtm).set_ivars(anchor);
        // SAFETY: ivars initialized before superclass init.
        unsafe { msg_send![super(this), init] }
    };
    let done = task.clone();
    let block: RcBlock<dyn Fn(*mut NSURL, *mut NSError)> =
        RcBlock::new(move |url: *mut NSURL, error: *mut NSError| {
            // SAFETY: AuthenticationServices invokes the block with live objects or nil.
            let callback = unsafe { url.as_ref() }.and_then(|url| url.absoluteString());
            let error = unsafe { error.as_ref() };
            if let Some(callback) = callback {
                if !done.redirect(&callback.to_string()) {
                    done.finish(Err(DeviceError::Unavailable));
                }
            } else if error.is_some_and(|error| {
                // SAFETY: the framework exports this constant on supported OS versions.
                *error.domain() == *unsafe { ASWebAuthenticationSessionErrorDomain }
                    && error.code() == ASWebAuthenticationSessionErrorCode::CanceledLogin.0
            }) {
                done.finish(Ok(Outcome::Cancelled));
            } else {
                done.finish(Err(DeviceError::Unavailable));
            }
        });
    let block_ptr = RcBlock::as_ptr(&block) as *mut DynBlock<dyn Fn(*mut NSURL, *mut NSError)>;
    // SAFETY: valid URL, block and main-thread context. New HTTPS callback API
    // is used only when present (iOS 17.4/macOS 14.4 and newer).
    let native = unsafe {
        let allocated = ASWebAuthenticationSession::alloc();
        if ASWebAuthenticationSession::class()
            .instance_method(sel!(initWithURL:callback:completionHandler:))
            .is_some()
        {
            let callback = if redirect.scheme() == "https" {
                ASWebAuthenticationSessionCallback::callbackWithHTTPSHost_path(
                    &NSString::from_str(redirect.host_str().unwrap_or_default()),
                    &NSString::from_str(redirect.path()),
                )
            } else {
                ASWebAuthenticationSessionCallback::callbackWithCustomScheme(&NSString::from_str(
                    redirect.scheme(),
                ))
            };
            ASWebAuthenticationSession::initWithURL_callback_completionHandler(
                allocated, &url, &callback, block_ptr,
            )
        } else if redirect.scheme() == "https" {
            task.finish(Err(DeviceError::Unsupported));
            return;
        } else {
            #[allow(
                deprecated,
                reason = "custom scheme sessions on older Apple OS versions"
            )]
            ASWebAuthenticationSession::initWithURL_callbackURLScheme_completionHandler(
                allocated,
                &url,
                Some(&NSString::from_str(redirect.scheme())),
                block_ptr,
            )
        }
    };
    // SAFETY: native session and provider are retained together, on main thread.
    unsafe {
        native.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*provider)));
    }
    let started = unsafe { native.start() };
    if !started {
        task.finish(Err(DeviceError::Unavailable));
        return;
    }
    ACTIVE.with_borrow_mut(|active| {
        *active = Some(Active {
            task: task.clone(),
            native,
            _provider: provider,
        })
    });
    drop(spawn(async move {
        let start = incular_core::time::Instant::now();
        while !task.is_finished() && start.elapsed() < TIMEOUT {
            if sleep(Duration::from_millis(100)).await.is_err() {
                break;
            }
        }
        task.finish(Ok(Outcome::Cancelled));
        post_to_ui_thread(move || cleanup(&task));
        Ok(())
    }));
}

use super::java;
use incular_platform::{
    device::{DeviceError, post_to_ui_thread, sleep, spawn},
    web_auth::{self, Outcome, Session, TIMEOUT},
};
use jni_sys::{JNIEnv, jboolean, jclass, jstring};
use std::{cell::RefCell, time::Duration};

thread_local! { static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) }; }

pub(super) fn install() {
    web_auth::install_host(|session| post_to_ui_thread(move || open(session)));
}

fn open(session: Session) {
    if session.is_finished() {
        return;
    }
    if session.request().redirect().scheme() == "http" {
        session.finish(Err(DeviceError::Unsupported));
        return;
    }
    let request = session.request();
    let opened = java::call_bool(
        c"openWebAuth",
        c"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
        &[
            java::Arg::Str(request.url().as_str()),
            java::Arg::Str(request.redirect().as_str()),
            java::Arg::Str(request.state()),
        ],
    );
    if !opened {
        session.finish(Err(DeviceError::Unavailable));
        return;
    }
    ACTIVE.with_borrow_mut(|active| *active = Some(session.clone()));
    drop(spawn(async move {
        let start = incular_core::time::Instant::now();
        while !session.is_finished() && start.elapsed() < TIMEOUT {
            if sleep(Duration::from_millis(100)).await.is_err() {
                break;
            }
        }
        session.finish(Ok(Outcome::Cancelled));
        post_to_ui_thread(move || {
            let removed = ACTIVE.with_borrow_mut(|active| {
                if active
                    .as_ref()
                    .is_some_and(|current| current.same_session(&session))
                {
                    active.take()
                } else {
                    None
                }
            });
            if removed.is_some() {
                java::call_bool(
                    c"cancelWebAuth",
                    c"(Ljava/lang/String;)Z",
                    &[java::Arg::Str(session.request().state())],
                );
            }
        });
        Ok(())
    }));
}

pub(super) extern "system" fn native_result(
    env: *mut JNIEnv,
    _class: jclass,
    address: jstring,
    redirect: jstring,
    state: jstring,
) -> jboolean {
    // SAFETY: all 3 strings originate from a JNI call on this environment.
    let (Some(address), Some(redirect), Some(state)) = (
        unsafe { java::string_from_java(env, address) },
        unsafe { java::string_from_java(env, redirect) },
        unsafe { java::string_from_java(env, state) },
    ) else {
        return 0;
    };
    let active = ACTIVE.with_borrow(|active| active.clone());
    let accepted = if let Some(active) = active {
        active.request().redirect().as_str() == redirect
            && active.request().state() == state
            && active.redirect(&address)
    } else {
        web_auth::receive_resumed(&redirect, &state, &address)
    };
    u8::from(accepted)
}

pub(super) extern "system" fn native_cancelled(env: *mut JNIEnv, _class: jclass, state: jstring) {
    // SAFETY: JNI passes a valid string and current environment.
    let Some(state) = (unsafe { java::string_from_java(env, state) }) else {
        return;
    };
    let active = ACTIVE.with_borrow(|active| active.clone());
    if let Some(active) = active
        && active.request().state() == state
    {
        active.finish(Ok(Outcome::Cancelled));
    }
}

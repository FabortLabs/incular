//! What an app sees of a check, with a fake in place of the system.

use incular_biometrics::{
    self as biometrics, BiometricError, BiometricRequest, BiometricStatus, Verified, VerifyOptions,
    VerifyReply,
};
use incular_platform::device::DeviceError;
use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Poll, Waker},
};

fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

/// Keeps the prompts open and hands them to the test.
fn open_prompts() -> (
    incular_platform::device::FakeHost,
    mpsc::Receiver<(VerifyOptions, VerifyReply)>,
) {
    let (sender, prompts) = mpsc::channel();
    let fake = biometrics::fake(move |request| {
        if let BiometricRequest::Verify { options, reply } = request {
            sender.send((options, reply)).expect("the test listens");
        }
    });
    (fake, prompts)
}

#[test]
fn only_a_recognized_user_passes() {
    async fn vault() -> Result<&'static str, BiometricError> {
        let _: Verified = biometrics::verify("Open the vault").await?;
        Ok("gold")
    }

    {
        let _owner = biometrics::fake(|request| request.answer(Ok(())));
        assert_eq!(poll(vault()), Poll::Ready(Ok("gold")));
    }
    for error in [
        BiometricError::Cancelled,
        BiometricError::NotRecognized,
        BiometricError::NotEnrolled,
        BiometricError::LockedOut,
        DeviceError::Unsupported.into(),
    ] {
        let answer = error.clone();
        let _fake = biometrics::fake(move |request| request.answer(Err(answer.clone())));
        assert_eq!(poll(vault()), Poll::Ready(Err(error)));
    }
    // A system that forgets to answer.
    let _broken = biometrics::fake(drop);
    assert_eq!(poll(vault()), Poll::Ready(Err(DeviceError::Stopped.into())));
}

#[test]
fn the_prompt_opens_with_the_call_and_gets_its_options() {
    let (_fake, prompts) = open_prompts();
    let mut check = biometrics::verify_with(VerifyOptions::new("Pay").biometrics_only());
    let (options, reply) = prompts.try_recv().expect("the prompt opens unpolled");
    assert_eq!(options.reason(), "Pay");
    assert!(options.is_biometrics_only());
    assert_eq!(poll(&mut check), Poll::Pending);
    reply.send(Err(BiometricError::NotRecognized));
    assert_eq!(
        poll(&mut check),
        Poll::Ready(Err(BiometricError::NotRecognized))
    );
    drop(biometrics::verify("Pay"));
    assert!(!prompts.recv().unwrap().0.is_biometrics_only());
}

#[test]
fn giving_up_closes_the_prompt_once() {
    let (_fake, prompts) = open_prompts();
    let closed = Arc::new(AtomicUsize::new(0));
    let close = |reply: &VerifyReply| {
        let closed = closed.clone();
        reply.on_cancel(move || {
            closed.fetch_add(1, Ordering::Relaxed);
        });
    };

    let check = biometrics::verify("Pay");
    let (_, reply) = prompts.recv().unwrap();
    close(&reply);
    drop(check);
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    reply.send(Err(BiometricError::Cancelled));
    assert_eq!(closed.load(Ordering::Relaxed), 1);

    // Given up before the system could open it.
    drop(biometrics::verify("Pay"));
    let (_, reply) = prompts.recv().unwrap();
    close(&reply);
    assert_eq!(closed.load(Ordering::Relaxed), 2);

    // Answered: there is nothing left to close.
    let check = biometrics::verify("Pay");
    let (_, reply) = prompts.recv().unwrap();
    close(&reply);
    reply.send(Ok(()));
    drop(check);
    assert_eq!(closed.load(Ordering::Relaxed), 2);
}

#[test]
fn an_empty_reason_never_reaches_the_system() {
    let _fake = biometrics::fake(|_| panic!("the system would end the app"));
    assert!(matches!(
        poll(biometrics::verify(" ")),
        Poll::Ready(Err(BiometricError::Device(DeviceError::Platform { .. })))
    ));
}

#[test]
fn the_status_goes_with_a_fakes_answer() {
    let status = |answer: Result<(), BiometricError>| {
        let _fake = biometrics::fake(move |request| request.answer(answer.clone()));
        poll(biometrics::status())
    };
    assert_eq!(status(Ok(())), Poll::Ready(Ok(BiometricStatus::Ready)));
    assert_eq!(
        status(Err(BiometricError::NotEnrolled)),
        Poll::Ready(Ok(BiometricStatus::NotEnrolled))
    );
    assert_eq!(
        status(Err(DeviceError::Unavailable.into())),
        Poll::Ready(Ok(BiometricStatus::Unavailable))
    );
    assert_eq!(
        status(Err(DeviceError::Unsupported.into())),
        Poll::Ready(Err(DeviceError::Unsupported))
    );
}

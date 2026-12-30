//! What an app sees of a print job, with a fake in place of the system.

use incular_platform::device::DeviceError;
use incular_printing::{self as printing, PrintJob, PrintOutcome, PrintRequest};
use std::{
    future::Future,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

const PDF: &[u8] = b"%PDF-1.7\n%%EOF\n";

fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn the_answer_says_how_the_window_closed() {
    for answer in [
        Ok(PrintOutcome::Sent),
        // Not an error: `?` goes on.
        Ok(PrintOutcome::Cancelled),
        Ok(PrintOutcome::Unknown),
        Err(DeviceError::Unavailable),
    ] {
        let result = answer.clone();
        let _fake = printing::fake(move |request| request.answer(result.clone()));
        assert_eq!(
            poll(printing::print(PrintJob::new("Invoice", PDF))),
            Poll::Ready(answer)
        );
    }
    // A system that forgets to answer.
    let _broken = printing::fake(drop);
    assert_eq!(
        poll(printing::print(PrintJob::new("Invoice", PDF))),
        Poll::Ready(Err(DeviceError::Stopped))
    );
}

#[test]
fn the_window_opens_with_the_call_and_gets_the_job() {
    let (sender, requests) = mpsc::channel();
    let _fake = printing::fake(move |request| sender.send(request).expect("the test listens"));
    let mut answer = printing::print(PrintJob::new("Invoice", PDF));
    let PrintRequest::Print { job, reply } =
        requests.try_recv().expect("the window opens unpolled")
    else {
        panic!("another request");
    };
    assert_eq!((job.name(), job.pdf()), ("Invoice", PDF));
    assert_eq!(poll(&mut answer), Poll::Pending);
    reply.send(Ok(PrintOutcome::Sent));
    assert_eq!(poll(&mut answer), Poll::Ready(Ok(PrintOutcome::Sent)));

    // Giving up the answer leaves the window alone.
    drop(printing::print(PrintJob::new("Invoice", PDF)));
    requests
        .try_recv()
        .expect("the window opened")
        .answer(Ok(PrintOutcome::Sent));
}

#[test]
fn other_data_never_reaches_the_system() {
    let _fake = printing::fake(|_| panic!("the system would show an empty page"));
    for data in [&b""[..], b"%PDF", b"<html>", b"\x89PNG\r\n\x1a\n"] {
        let Poll::Ready(Err(DeviceError::Platform { message, .. })) =
            poll(printing::print(PrintJob::new("Invoice", data)))
        else {
            panic!("{data:?} was accepted");
        };
        assert!(message.contains("Invoice"), "{message}");
    }
}

#[test]
fn a_job_always_has_a_name() {
    assert_eq!(PrintJob::new(" ", PDF).name(), "Document");
    // The bytes stay out of logs.
    assert_eq!(
        format!("{:?}", PrintJob::new("Invoice", PDF)),
        r#"PrintJob { name: "Invoice", bytes: 15 }"#
    );
}

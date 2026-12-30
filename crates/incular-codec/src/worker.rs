//! Runs a codec whose calls wait on a thread of its own.

use crate::{
    pipe::BoxedEngine,
    port::{Engine, Outlet},
};
use incular_platform::device::{DeviceError, DeviceReply};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

/// A codec on its thread. It is made, used and dropped there.
pub(crate) trait Work<I> {
    /// Uses an input. The outputs go to the outlet that the codec was opened
    /// with.
    fn push(&mut self, input: I) -> Result<(), DeviceError>;

    /// Sends the outputs that are left.
    fn finish(&mut self) -> Result<(), DeviceError>;

    /// Sends outputs that became ready meanwhile, for a codec that has to be
    /// asked for them. Called when no input waits. `Some` is how soon to ask
    /// again; `None` is only after the next input.
    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        Ok(None)
    }
}

struct Worker<I>(mpsc::Sender<Order<I>>);

enum Order<I> {
    Input(I),
    Finish,
}

impl<I: Send> Engine<I> for Worker<I> {
    fn push(&mut self, input: I) {
        // The thread is gone after a failure, which the outlet reported.
        let _ = self.0.send(Order::Input(input));
    }

    fn finish(&mut self) {
        let _ = self.0.send(Order::Finish);
    }
}

/// Runs what `open` makes on a new thread, and answers `reply` with it.
pub(crate) fn run<I: Send + 'static, O: Send + 'static, W: Work<I>>(
    outlet: Outlet<O>,
    reply: DeviceReply<BoxedEngine<I>>,
    open: impl FnOnce(Outlet<O>) -> Result<W, DeviceError> + Send + 'static,
) {
    let (orders, inbox) = mpsc::channel();
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-codec".into())
            .spawn(move || {
                let mut work = match open(outlet.clone()) {
                    Ok(work) => work,
                    Err(error) => return reply.send(Err(error)),
                };
                reply.send(Ok(Box::new(Worker(orders))));
                if let Err(error) = serve(&mut work, &inbox, &outlet) {
                    outlet.fail(error);
                }
            }),
    );
}

fn serve<I, O>(
    work: &mut impl Work<I>,
    inbox: &mpsc::Receiver<Order<I>>,
    outlet: &Outlet<O>,
) -> Result<(), DeviceError> {
    loop {
        let order = match inbox.try_recv() {
            Ok(order) => Ok(order),
            Err(_) => match work.poll()? {
                Some(soon) => inbox.recv_timeout(soon),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            },
        };
        match order {
            Ok(Order::Input(input)) => {
                // Only the app stops halfway.
                if outlet.is_abandoned() {
                    return Ok(());
                }
                work.push(input)?;
                outlet.taken();
            }
            Ok(Order::Finish) => {
                work.finish()?;
                outlet.finish();
                return Ok(());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

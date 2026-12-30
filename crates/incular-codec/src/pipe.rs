//! Draws inputs out of a stream, one at a time as the codec has room, and hands
//! its outputs out. What is particular to video, sound, decoders and encoders is
//! a [`Plan`].

use crate::port::{Engine, Outlet, Port, Progress};
use futures_core::Stream;
use incular_platform::device::{DeviceError, DeviceFuture};
use std::{
    collections::VecDeque,
    future::Future as _,
    pin::Pin,
    task::{Context, Poll},
};

pub(crate) type BoxedEngine<I> = Box<dyn Engine<I>>;
/// The app's stream, with [`Feed`](crate::Feed) applied.
pub(crate) type Input<I> = Pin<Box<dyn Stream<Item = Result<I, DeviceError>> + Send>>;

pub(crate) trait Plan<I, O>: Send {
    /// Makes of an input what the engine takes: nothing, one or several.
    fn prepare(&mut self, input: I, ready: &mut VecDeque<I>) -> Result<(), DeviceError>;

    /// Whether `next` needs another engine than the one that runs, which
    /// finishes first.
    fn is_other(&self, next: &I) -> bool;

    /// Starts an engine for `first` and what follows it.
    fn open(&mut self, first: &I, outlet: Outlet<O>) -> DeviceFuture<BoxedEngine<I>>;

    /// The last touch to an output.
    fn complete(&self, output: O) -> O {
        output
    }
}

enum Stage<I, O> {
    Idle,
    Opening(DeviceFuture<BoxedEngine<I>>, Port<O>),
    Running(BoxedEngine<I>, Port<O>),
    /// It was told to finish, and is kept until it has.
    Finishing(BoxedEngine<I>, Port<O>),
    Ended,
}

pub(crate) struct Pipe<I, O> {
    /// `None` after its end.
    input: Option<Input<I>>,
    ready: VecDeque<I>,
    plan: Box<dyn Plan<I, O>>,
    stage: Stage<I, O>,
}

impl<I, O> Pipe<I, O> {
    pub(crate) fn new(input: Input<I>, plan: impl Plan<I, O> + 'static) -> Self {
        Self {
            input: Some(input),
            ready: VecDeque::new(),
            plan: Box::new(plan),
            stage: Stage::Idle,
        }
    }

    pub(crate) fn poll_next(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<O, DeviceError>>> {
        match self.poll(context) {
            Poll::Ready(Err(error)) => {
                self.input = None;
                self.ready.clear();
                self.stage = Stage::Ended;
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(Ok(output)) => Poll::Ready(output.map(Ok)),
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll(&mut self, context: &mut Context<'_>) -> Poll<Result<Option<O>, DeviceError>> {
        loop {
            // Each arm puts the stage back or sets the next one.
            match std::mem::replace(&mut self.stage, Stage::Ended) {
                Stage::Ended => return Poll::Ready(Ok(None)),
                Stage::Idle => {
                    let next = self.poll_input(context);
                    self.stage = Stage::Idle;
                    match next {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                        Poll::Ready(Ok(false)) => self.stage = Stage::Ended,
                        Poll::Ready(Ok(true)) => {
                            let (port, outlet) = Port::new();
                            let engine = self.plan.open(&self.ready[0], outlet);
                            self.stage = Stage::Opening(engine, port);
                        }
                    }
                }
                Stage::Opening(mut opening, port) => match Pin::new(&mut opening).poll(context) {
                    Poll::Ready(engine) => self.stage = Stage::Running(engine?, port),
                    Poll::Pending => {
                        self.stage = Stage::Opening(opening, port);
                        return Poll::Pending;
                    }
                },
                Stage::Running(mut engine, port) => {
                    match port.poll(context) {
                        Progress::Output(output) => {
                            self.stage = Stage::Running(engine, port);
                            return Poll::Ready(Ok(Some(self.plan.complete(output))));
                        }
                        // Nobody told it to.
                        Progress::Ended(end) => {
                            return Poll::Ready(Err(end.err().unwrap_or(DeviceError::Stopped)));
                        }
                        Progress::Busy => {
                            self.stage = Stage::Running(engine, port);
                            return Poll::Pending;
                        }
                        Progress::Hungry => {}
                    }
                    let next = self.poll_input(context);
                    match next {
                        Poll::Pending => {
                            self.stage = Stage::Running(engine, port);
                            return Poll::Pending;
                        }
                        Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                        Poll::Ready(Ok(true)) if !self.plan.is_other(&self.ready[0]) => {
                            port.add_waiting();
                            engine.push(self.ready.pop_front().expect("seen above"));
                            self.stage = Stage::Running(engine, port);
                        }
                        Poll::Ready(Ok(_)) => {
                            engine.finish();
                            self.stage = Stage::Finishing(engine, port);
                        }
                    }
                }
                Stage::Finishing(engine, port) => match port.poll(context) {
                    Progress::Output(output) => {
                        self.stage = Stage::Finishing(engine, port);
                        return Poll::Ready(Ok(Some(self.plan.complete(output))));
                    }
                    Progress::Hungry | Progress::Busy => {
                        self.stage = Stage::Finishing(engine, port);
                        return Poll::Pending;
                    }
                    Progress::Ended(end) => {
                        end?;
                        self.stage = Stage::Idle;
                    }
                },
            }
        }
    }

    /// Whether there is something in `ready`, or no more to come.
    fn poll_input(&mut self, context: &mut Context<'_>) -> Poll<Result<bool, DeviceError>> {
        while self.ready.is_empty() {
            let Some(input) = &mut self.input else {
                return Poll::Ready(Ok(false));
            };
            match input.as_mut().poll_next(context) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(item)) => self.plan.prepare(item?, &mut self.ready)?,
                Poll::Ready(None) => self.input = None,
            }
        }
        Poll::Ready(Ok(true))
    }
}

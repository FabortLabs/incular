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

    /// Something was damaged. Makes `ready` start where a new engine, or the one
    /// that runs, can go on, and says whether that is possible.
    fn recover(&mut self, _ready: &mut VecDeque<I>) -> bool {
        false
    }

    /// `ready` lost its first to the engine.
    fn pushed(&mut self) {}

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

/// How many engines in a row may break down before they have an output. A key
/// frame may be damaged too, but not all of them.
const TRIES: u32 = 3;

pub(crate) struct Pipe<I, O> {
    /// `None` after its end.
    input: Option<Input<I>>,
    /// Why the input ended, for after the last output.
    end: Option<DeviceError>,
    ready: VecDeque<I>,
    plan: Box<dyn Plan<I, O>>,
    stage: Stage<I, O>,
    /// What came before was fine, so an error is damage and not a wrong format.
    has_prepared: bool,
    has_output: bool,
    /// Engines since the last output that broke down.
    failures: u32,
    lost: u64,
}

impl<I, O> Pipe<I, O> {
    pub(crate) fn new(input: Input<I>, plan: impl Plan<I, O> + 'static) -> Self {
        Self {
            input: Some(input),
            end: None,
            ready: VecDeque::new(),
            plan: Box::new(plan),
            stage: Stage::Idle,
            has_prepared: false,
            has_output: false,
            failures: 0,
            lost: 0,
        }
    }

    /// Takes no more input. What is inside still comes out.
    pub(crate) fn finish(&mut self) {
        self.input = None;
    }

    /// How often something was left out.
    pub(crate) const fn lost(&self) -> u64 {
        self.lost
    }

    pub(crate) fn poll_next(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<O, DeviceError>>> {
        match self.poll(context) {
            Poll::Ready(Err(error)) => {
                let error = self.end.take().unwrap_or(error);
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
                        Poll::Ready(false) => {
                            self.stage = Stage::Ended;
                            // Whoever writes a file must not take a part for
                            // the whole.
                            let is_whole = self.lost == 0;
                            let error = self.end.take().or_else(|| {
                                (!is_whole).then(|| crate::failure("something was left out"))
                            });
                            if let Some(error) = error {
                                return Poll::Ready(Err(error));
                            }
                        }
                        Poll::Ready(true) => {
                            let (port, outlet) = Port::new();
                            let engine = self.plan.open(&self.ready[0], outlet);
                            self.stage = Stage::Opening(engine, port);
                        }
                    }
                }
                Stage::Opening(mut opening, port) => match Pin::new(&mut opening).poll(context) {
                    Poll::Ready(Ok(engine)) => self.stage = Stage::Running(engine, port),
                    // Another try would not change that.
                    Poll::Ready(Err(DeviceError::Unsupported)) => {
                        return Poll::Ready(Err(DeviceError::Unsupported));
                    }
                    Poll::Ready(Err(error)) => {
                        // The first may be damaged.
                        self.ready.pop_front();
                        self.plan.pushed();
                        self.replace_engine(error)?;
                    }
                    Poll::Pending => {
                        self.stage = Stage::Opening(opening, port);
                        return Poll::Pending;
                    }
                },
                Stage::Running(mut engine, port) => {
                    let progress = port.poll(context);
                    self.lost += port.take_lost();
                    match progress {
                        Progress::Output(output) => {
                            self.stage = Stage::Running(engine, port);
                            return Poll::Ready(Ok(Some(self.complete(output))));
                        }
                        // Nobody told it to.
                        Progress::Ended(end) => {
                            self.replace_engine(end.err().unwrap_or(DeviceError::Stopped))?;
                            continue;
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
                        Poll::Ready(true) if !self.plan.is_other(&self.ready[0]) => {
                            port.add_waiting();
                            engine.push(self.ready.pop_front().expect("seen above"));
                            self.plan.pushed();
                            self.stage = Stage::Running(engine, port);
                        }
                        Poll::Ready(_) => {
                            engine.finish();
                            self.stage = Stage::Finishing(engine, port);
                        }
                    }
                }
                Stage::Finishing(engine, port) => {
                    let progress = port.poll(context);
                    self.lost += port.take_lost();
                    match progress {
                        Progress::Output(output) => {
                            self.stage = Stage::Finishing(engine, port);
                            return Poll::Ready(Ok(Some(self.complete(output))));
                        }
                        Progress::Hungry | Progress::Busy => {
                            self.stage = Stage::Finishing(engine, port);
                            return Poll::Pending;
                        }
                        Progress::Ended(end) => {
                            self.stage = Stage::Idle;
                            if let Err(error) = end {
                                self.replace_engine(error)?;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Whether there is something in `ready`, or no more to come.
    fn poll_input(&mut self, context: &mut Context<'_>) -> Poll<bool> {
        while self.ready.is_empty() {
            let Some(input) = &mut self.input else {
                return Poll::Ready(false);
            };
            match input.as_mut().poll_next(context) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => self.input = None,
                Poll::Ready(Some(item)) => {
                    let is_damaged = item.is_ok() && self.has_prepared;
                    match item.and_then(|item| self.plan.prepare(item, &mut self.ready)) {
                        Ok(()) => self.has_prepared = true,
                        Err(_) if is_damaged && self.plan.recover(&mut self.ready) => {
                            self.lost += 1;
                        }
                        Err(error) => {
                            self.input = None;
                            self.end = Some(error);
                        }
                    }
                }
            }
        }
        Poll::Ready(true)
    }

    fn complete(&mut self, output: O) -> O {
        self.has_output = true;
        self.failures = 0;
        self.plan.complete(output)
    }

    /// Goes on after an engine broke down, if it was an input that broke it.
    fn replace_engine(&mut self, error: DeviceError) -> Result<(), DeviceError> {
        self.failures += 1;
        if !self.has_output || self.failures > TRIES || !self.plan.recover(&mut self.ready) {
            return Err(error);
        }
        self.lost += 1;
        self.stage = Stage::Idle;
        Ok(())
    }
}

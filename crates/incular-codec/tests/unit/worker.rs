//! Codecs that wait, on threads of their own.

use crate::{
    from_iter,
    pipe::{BoxedEngine, Pipe, Plan},
    port::Outlet,
    stream::input,
    worker::{Work, run},
};
use incular_platform::device::{DeviceError, DeviceFuture};
use pollster::block_on;
use std::{
    collections::VecDeque,
    future::poll_fn,
    sync::mpsc::{Sender, channel},
    time::Duration,
};

/// Gives each number back one input later. 13 breaks it. The rest comes when it
/// is asked.
struct Late {
    kept: Option<u32>,
    outlet: Outlet<u32>,
    asks: bool,
    gone: Sender<()>,
}

impl Work<u32> for Late {
    fn push(&mut self, input: u32) -> Result<(), DeviceError> {
        if input == 13 {
            return Err(DeviceError::Unavailable);
        }
        if let Some(kept) = self.kept.replace(input) {
            self.outlet.send(kept);
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        if let Some(kept) = self.kept.take() {
            self.outlet.send(kept);
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        if self.asks {
            self.finish()?;
        }
        Ok(self.asks.then_some(Duration::from_millis(1)))
    }
}

impl Drop for Late {
    fn drop(&mut self) {
        _ = self.gone.send(());
    }
}

struct Threads {
    is_open: bool,
    asks: bool,
    gone: Sender<()>,
}

impl Plan<u32, u32> for Threads {
    fn prepare(&mut self, input: u32, ready: &mut VecDeque<u32>) -> Result<(), DeviceError> {
        ready.push_back(input);
        Ok(())
    }

    fn is_other(&self, _next: &u32) -> bool {
        !self.is_open
    }

    fn open(&mut self, first: &u32, outlet: Outlet<u32>) -> DeviceFuture<BoxedEngine<u32>> {
        self.is_open = true;
        let (first, asks, gone) = (*first, self.asks, self.gone.clone());
        let (reply, answer) = DeviceFuture::channel();
        run(outlet, reply, move |outlet| {
            if first == 0 {
                return Err(DeviceError::Unsupported);
            }
            Ok(Late {
                kept: None,
                outlet,
                asks,
                gone,
            })
        });
        answer
    }
}

fn pipe(inputs: Vec<u32>, asks: bool, gone: Sender<()>) -> Pipe<u32, u32> {
    let plan = Threads {
        is_open: false,
        asks,
        gone,
    };
    Pipe::new(input(from_iter(inputs)), plan)
}

fn next(pipe: &mut Pipe<u32, u32>) -> Option<Result<u32, DeviceError>> {
    block_on(poll_fn(|context| pipe.poll_next(context)))
}

#[test]
fn everything_comes_out_in_order() {
    for asks in [false, true] {
        let (gone, is_gone) = channel();
        let mut pipe = pipe((100..400).collect(), asks, gone);
        for number in 100..400 {
            assert_eq!(next(&mut pipe), Some(Ok(number)));
        }
        assert_eq!(next(&mut pipe), None);
        is_gone.recv().unwrap();
    }
}

#[test]
fn failures_reach_the_reader() {
    let (gone, is_gone) = channel();
    let mut broken = pipe(vec![1, 2, 13, 3], false, gone.clone());
    assert_eq!(next(&mut broken), Some(Ok(1)));
    assert_eq!(next(&mut broken), Some(Err(DeviceError::Unavailable)));
    assert_eq!(next(&mut broken), None);
    is_gone.recv().unwrap();

    let mut missing = pipe(vec![0], false, gone);
    assert_eq!(next(&mut missing), Some(Err(DeviceError::Unsupported)));
}

#[test]
fn dropping_the_stream_ends_the_thread() {
    for asks in [false, true] {
        let (gone, is_gone) = channel();
        let mut pipe = pipe((100..400).collect(), asks, gone);
        assert_eq!(next(&mut pipe), Some(Ok(100)));
        drop(pipe);
        is_gone.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}

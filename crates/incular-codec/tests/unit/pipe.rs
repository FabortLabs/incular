//! A pipe with an engine that does only what the test tells it.

use crate::{
    from_iter,
    pipe::{BoxedEngine, Pipe, Plan},
    port::{Engine, Outlet},
    stream::input,
};
use incular_platform::device::{DeviceError, DeviceFuture, DeviceReply};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

#[derive(Default)]
struct Bench {
    /// What each engine got, and 0 where it was told to finish.
    engines: Mutex<Vec<Vec<u32>>>,
    outlets: Mutex<Vec<Outlet<u32>>>,
    dropped: AtomicUsize,
    /// Engines that open later.
    opening: Mutex<Vec<DeviceReply<BoxedEngine<u32>>>>,
    opens_late: bool,
}

struct Probe(Arc<Bench>, usize);

impl Engine<u32> for Probe {
    fn push(&mut self, input: u32) {
        self.0.engines.lock().unwrap()[self.1].push(input);
    }

    fn finish(&mut self) {
        self.0.engines.lock().unwrap()[self.1].push(0);
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::Relaxed);
    }
}

/// Each ten has an engine of its own. Numbers above 90 cannot be prepared.
struct Tens(Arc<Bench>, Option<u32>);

/// Goes on after damage, with whatever comes next.
struct Tough(Tens);

impl Plan<u32, u32> for Tough {
    fn prepare(&mut self, input: u32, ready: &mut VecDeque<u32>) -> Result<(), DeviceError> {
        self.0.prepare(input, ready)
    }

    fn is_other(&self, next: &u32) -> bool {
        self.0.is_other(next)
    }

    fn open(&mut self, first: &u32, outlet: Outlet<u32>) -> DeviceFuture<BoxedEngine<u32>> {
        self.0.open(first, outlet)
    }

    fn recover(&mut self, _ready: &mut VecDeque<u32>) -> bool {
        true
    }
}

impl Plan<u32, u32> for Tens {
    fn prepare(&mut self, input: u32, ready: &mut VecDeque<u32>) -> Result<(), DeviceError> {
        if input > 90 {
            return Err(DeviceError::Unavailable);
        }
        ready.push_back(input);
        Ok(())
    }

    fn is_other(&self, next: &u32) -> bool {
        Some(next / 10) != self.1
    }

    fn open(&mut self, first: &u32, outlet: Outlet<u32>) -> DeviceFuture<BoxedEngine<u32>> {
        self.1 = Some(first / 10);
        let mut engines = self.0.engines.lock().unwrap();
        engines.push(Vec::new());
        self.0.outlets.lock().unwrap().push(outlet);
        let engine: BoxedEngine<u32> = Box::new(Probe(self.0.clone(), engines.len() - 1));
        if self.0.opens_late {
            let (reply, answer) = DeviceFuture::channel();
            self.0.opening.lock().unwrap().push(reply);
            return answer;
        }
        DeviceFuture::ready(Ok(engine))
    }

    fn complete(&self, output: u32) -> u32 {
        output * 100
    }
}

#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

struct Test {
    bench: Arc<Bench>,
    pipe: Pipe<u32, u32>,
    wakes: Arc<Wakes>,
}

impl Test {
    fn new(inputs: impl IntoIterator<Item = u32>) -> Self {
        Self::on(Bench::default(), inputs)
    }

    fn on(bench: Bench, inputs: impl IntoIterator<Item = u32>) -> Self {
        let bench = Arc::new(bench);
        let inputs: Vec<u32> = inputs.into_iter().collect();
        Self {
            pipe: Pipe::new(input(from_iter(inputs)), Tens(bench.clone(), None)),
            bench,
            wakes: Arc::default(),
        }
    }

    fn poll(&mut self) -> Poll<Option<Result<u32, DeviceError>>> {
        let waker = Waker::from(self.wakes.clone());
        self.pipe.poll_next(&mut Context::from_waker(&waker))
    }

    fn outlet(&self, engine: usize) -> Outlet<u32> {
        self.bench.outlets.lock().unwrap()[engine].clone()
    }

    fn got(&self, engine: usize) -> Vec<u32> {
        self.bench.engines.lock().unwrap()[engine].clone()
    }

    fn wakes(&self) -> usize {
        self.wakes.0.load(Ordering::Relaxed)
    }

    fn dropped(&self) -> usize {
        self.bench.dropped.load(Ordering::Relaxed)
    }
}

const PENDING: Poll<Option<Result<u32, DeviceError>>> = Poll::Pending;

fn output(number: u32) -> Poll<Option<Result<u32, DeviceError>>> {
    Poll::Ready(Some(Ok(number)))
}

fn failed(error: DeviceError) -> Poll<Option<Result<u32, DeviceError>>> {
    Poll::Ready(Some(Err(error)))
}

#[test]
fn only_three_inputs_wait_for_a_busy_codec() {
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 3]);

    // An output does not make room; letting go of an input does.
    test.outlet(0).send(7);
    assert_eq!(test.wakes(), 1);
    assert_eq!(test.poll(), output(700));
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 3]);
    test.outlet(0).taken();
    assert_eq!(test.wakes(), 2);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 3, 4]);
}

#[test]
fn the_end_waits_for_the_last_output() {
    let mut test = Test::new([1]);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 0]);
    let outlet = test.outlet(0);
    outlet.send(1);
    outlet.send(2);
    outlet.finish();
    // What comes after the end counts for nothing.
    outlet.send(3);
    outlet.fail(DeviceError::Busy);
    assert_eq!(test.poll(), output(100));
    assert_eq!(test.poll(), output(200));
    assert_eq!(test.poll(), Poll::Ready(None));
    assert_eq!(test.poll(), Poll::Ready(None));
    assert_eq!(test.dropped(), 1);
}

#[test]
fn another_kind_of_input_waits_for_the_engine_before() {
    let mut test = Test::new([1, 2, 11, 12]);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 0]);
    let outlet = test.outlet(0);
    outlet.send(1);
    assert_eq!(test.poll(), output(100));
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.bench.engines.lock().unwrap().len(), 1);
    outlet.finish();
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.dropped(), 1);
    assert_eq!(test.got(1), [11, 12, 0]);
    test.outlet(1).finish();
    assert_eq!(test.poll(), Poll::Ready(None));
}

#[test]
fn whatever_goes_wrong_comes_out_once() {
    // The codec breaks down, after the outputs it had.
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).send(1);
    test.outlet(0).fail(DeviceError::Busy);
    assert_eq!(test.poll(), output(100));
    assert_eq!(test.poll(), failed(DeviceError::Busy));
    assert_eq!(test.dropped(), 1);
    assert_eq!(test.poll(), Poll::Ready(None));

    // It ends without having been told to.
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).finish();
    assert_eq!(test.poll(), failed(DeviceError::Stopped));

    // It vanishes.
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    test.bench.outlets.lock().unwrap().clear();
    assert_eq!(test.poll(), failed(DeviceError::Stopped));

    // It vanishes instead of finishing.
    let mut test = Test::new([1]);
    assert_eq!(test.poll(), PENDING);
    test.bench.outlets.lock().unwrap().clear();
    assert_eq!(test.poll(), failed(DeviceError::Stopped));

    // An input makes no sense.
    let mut test = Test::new([1, 99, 2]);
    assert_eq!(test.poll(), PENDING);
    // What came before it still comes out.
    assert_eq!(test.got(0), [1, 0]);
    test.outlet(0).send(1);
    assert_eq!(test.poll(), output(100));
    test.outlet(0).finish();
    assert_eq!(test.poll(), failed(DeviceError::Unavailable));
    assert_eq!(test.dropped(), 1);
    assert_eq!(test.poll(), Poll::Ready(None));
}

impl Test {
    fn tough(inputs: impl IntoIterator<Item = u32>) -> Self {
        let mut test = Self::new([]);
        let inputs: Vec<u32> = inputs.into_iter().collect();
        let plan = Tough(Tens(test.bench.clone(), None));
        test.pipe = Pipe::new(input(from_iter(inputs)), plan);
        test
    }
}

#[test]
fn damage_ends_nothing() {
    let mut test = Test::tough([1, 99, 2, 3, 4, 5]);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 3]);
    assert_eq!(test.pipe.lost(), 1);
    test.outlet(0).send(1);
    test.outlet(0).fail(DeviceError::Busy);
    assert_eq!(test.poll(), output(1));
    // Another engine goes on, and may break down too.
    assert_eq!(test.poll(), PENDING);
    assert_eq!((test.pipe.lost(), test.dropped()), (2, 1));
    assert_eq!(test.got(1), [4, 5, 0]);
    test.outlet(1).fail(DeviceError::Busy);
    assert!(matches!(test.poll(), Poll::Ready(Some(Err(_)))));
    assert_eq!(test.poll(), Poll::Ready(None));
    assert_eq!(test.pipe.lost(), 3);
}

#[test]
fn a_part_does_not_look_like_the_whole() {
    let is_error = |poll: Poll<_>| matches!(poll, Poll::Ready(Some(Err::<u32, _>(_))));
    // The system took something away while the codec ran.
    let mut test = Test::new([1, 2]);
    assert_eq!(test.poll(), PENDING);
    let outlet = test.outlet(0);
    outlet.lose();
    outlet.send(2);
    assert_eq!(test.poll(), output(200));
    assert_eq!(test.pipe.lost(), 1);
    outlet.finish();
    assert!(is_error(test.poll()));
    assert_eq!(test.poll(), Poll::Ready(None));

    // Or at the very end, or from an engine before the last.
    let mut test = Test::new([1, 11]);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).lose();
    test.outlet(0).finish();
    assert_eq!(test.poll(), PENDING);
    test.outlet(1).send(11);
    test.outlet(1).finish();
    assert_eq!(test.poll(), output(1100));
    assert!(is_error(test.poll()));
    assert_eq!(test.pipe.lost(), 1);

    // The input's own error says more.
    let mut test = Test::new([1, 99]);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).lose();
    test.outlet(0).finish();
    assert_eq!(test.poll(), failed(DeviceError::Unavailable));
}

#[test]
fn a_codec_that_never_works_is_an_error() {
    // Not one output: it is the format, and no damage.
    let mut test = Test::tough(1..90);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).fail(DeviceError::Busy);
    assert_eq!(test.poll(), failed(DeviceError::Busy));
    assert_eq!(test.pipe.lost(), 0);
    let mut test = Test::tough([99, 1]);
    assert_eq!(test.poll(), failed(DeviceError::Unavailable));

    // It worked once.
    let mut test = Test::tough(1..90);
    assert_eq!(test.poll(), PENDING);
    test.outlet(0).send(1);
    assert_eq!(test.poll(), output(1));
    for engine in 0..3 {
        test.outlet(engine).fail(DeviceError::Busy);
        assert_eq!(test.poll(), PENDING);
    }
    test.outlet(3).fail(DeviceError::Busy);
    assert_eq!(test.poll(), failed(DeviceError::Busy));
}

#[test]
fn what_went_in_comes_out_after_a_stop() {
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    test.pipe.finish();
    test.outlet(0).taken();
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 2, 3, 0]);
    test.outlet(0).send(3);
    test.outlet(0).finish();
    assert_eq!(test.poll(), output(300));
    assert_eq!(test.poll(), Poll::Ready(None));
}

#[test]
fn an_engine_may_take_its_time_to_open() {
    let bench = Bench {
        opens_late: true,
        ..Bench::default()
    };
    let mut test = Test::on(bench, [1]);
    assert_eq!(test.poll(), PENDING);
    let reply = test.bench.opening.lock().unwrap().pop().unwrap();
    reply.send(Ok(Box::new(Probe(test.bench.clone(), 0))));
    assert_eq!(test.wakes(), 1);
    assert_eq!(test.poll(), PENDING);
    assert_eq!(test.got(0), [1, 0]);

    let bench = Bench {
        opens_late: true,
        ..Bench::default()
    };
    let mut test = Test::on(bench, [1]);
    assert_eq!(test.poll(), PENDING);
    test.bench.opening.lock().unwrap().clear();
    assert_eq!(test.poll(), failed(DeviceError::Stopped));
}

#[test]
fn nobody_reads_any_more() {
    let mut test = Test::new(1..10);
    assert_eq!(test.poll(), PENDING);
    let outlet = test.outlet(0);
    outlet.send(1);
    assert!(!outlet.is_abandoned());
    let Test { bench, pipe, wakes } = test;
    drop(pipe);
    assert!(outlet.is_abandoned());
    assert_eq!(bench.dropped.load(Ordering::Relaxed), 1);
    let before = wakes.0.load(Ordering::Relaxed);
    outlet.send(2);
    outlet.taken();
    outlet.finish();
    assert_eq!(wakes.0.load(Ordering::Relaxed), before);
}

#[test]
fn nothing_in_and_nothing_out() {
    let mut test = Test::new([]);
    assert_eq!(test.poll(), Poll::Ready(None));
    assert!(test.bench.engines.lock().unwrap().is_empty());
}

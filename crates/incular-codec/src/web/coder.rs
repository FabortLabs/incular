//! What the encoders and decoders of WebCodecs have in common.

use super::js::{self, Class, JsCoder};
use crate::{
    pipe::BoxedEngine,
    port::{Engine, Outlet},
};
use incular_platform::device::DeviceError;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::{JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// Browsers count time in whole microseconds. These are the times of the inputs
/// that are inside, to give their outputs the exact ones.
#[derive(Default)]
pub(super) struct Times(RefCell<BTreeMap<u64, Duration>>);

impl Times {
    /// The time for the browser.
    pub(super) fn add(&self, time: Duration) -> f64 {
        let micros = time.as_micros() as u64;
        self.0.borrow_mut().entry(micros).or_insert(time);
        micros as f64
    }

    /// The time of an output. Outputs come in order, so earlier ones that are
    /// still here were left out.
    pub(super) fn take(&self, micros: f64) -> Duration {
        // A codec that needs a start of silence may count from below zero,
        // which the conversion makes zero.
        let micros = micros as u64;
        let mut times = self.0.borrow_mut();
        let mut left = times.split_off(&micros);
        let exact = left.remove(&micros);
        *times = left;
        exact.unwrap_or(Duration::from_micros(micros))
    }
}

struct Shared<O> {
    outlet: Outlet<O>,
    times: Times,
    /// The inputs that the coder has not used yet, as far as the outlet knows.
    waiting: Cell<u32>,
}

impl<O> Shared<O> {
    /// The queue of the coder became shorter.
    fn dequeued(&self, left: u32) {
        let used = self.waiting.get().saturating_sub(left);
        // Each call below may push the next input.
        self.waiting.set(self.waiting.get() - used);
        for _ in 0..used {
            self.outlet.taken();
        }
    }
}

type Submit<I> = Box<dyn FnMut(&JsCoder, &Times, I) -> Result<(), DeviceError>>;

struct Coder<I, O> {
    js: JsCoder,
    shared: Rc<Shared<O>>,
    submit: Submit<I>,
}

/// A page without shared memory has one thread, so nothing crosses threads.
#[cfg(not(target_feature = "atomics"))]
// SAFETY: as above.
unsafe impl<I, O> Send for Coder<I, O> {}

/// Starts a coder. `submit` gives it an input, and `read` makes something of
/// each output, also of one that comes too late.
pub(super) fn open<I: 'static, O: Send + 'static>(
    class: Class,
    config: &JsValue,
    outlet: Outlet<O>,
    submit: impl FnMut(&JsCoder, &Times, I) -> Result<(), DeviceError> + 'static,
    mut read: impl FnMut(JsValue, &Times) -> Result<O, DeviceError> + 'static,
) -> Result<BoxedEngine<I>, DeviceError> {
    let shared = Rc::new(Shared {
        outlet,
        times: Times::default(),
        waiting: Cell::new(0),
    });
    // The browser owns the three functions, as it may call them once more after
    // the end. They hold nothing of the browser's, so it can collect them.
    let output = {
        let shared = shared.clone();
        Closure::<dyn FnMut(JsValue)>::new(move |output| match read(output, &shared.times) {
            Ok(output) => shared.outlet.send(output),
            Err(error) => shared.outlet.fail(error),
        })
    };
    let error = {
        let shared = shared.clone();
        Closure::<dyn FnMut(JsValue)>::new(move |error| shared.outlet.fail(js::failure(&error)))
    };
    let dequeue = {
        let shared = shared.clone();
        Closure::<dyn FnMut(JsValue)>::new(move |event| {
            let coder = js::get(&event, "target");
            shared.dequeued(js::number(&coder, class.queue_size()) as u32);
        })
    };
    let coder = Coder {
        js: js::coder(class, &output.into_js_value(), &error.into_js_value())?,
        shared,
        submit: Box::new(submit),
    };
    coder.js.set_ondequeue(&dequeue.into_js_value());
    let configured = coder.js.configure(config);
    configured.map_err(|error| js::failure(&error))?;
    Ok(Box::new(coder))
}

impl<I, O: Send + 'static> Engine<I> for Coder<I, O> {
    fn push(&mut self, input: I) {
        self.shared.waiting.update(|waiting| waiting + 1);
        if let Err(error) = (self.submit)(&self.js, &self.shared.times, input) {
            self.shared.outlet.fail(error);
        }
    }

    fn finish(&mut self) {
        let flushed = self.js.flush();
        let shared = self.shared.clone();
        spawn_local(async move {
            let end = match flushed {
                Ok(flushed) => JsFuture::from(flushed).await.map(drop),
                Err(error) => Err(error),
            };
            match end {
                Ok(()) => shared.outlet.finish(),
                Err(error) => shared.outlet.fail(js::failure(&error)),
            }
        });
    }
}

impl<I, O> Drop for Coder<I, O> {
    fn drop(&mut self) {
        self.js.set_ondequeue(&JsValue::NULL);
        // Fails if an error closed it before.
        let _ = self.js.close();
    }
}

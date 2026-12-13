use std::{
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    task::{Context, Poll, Waker},
};

use incular_core::{ComputeError, ComputeOptions, IS_WEB, compute};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub async fn verify_compute() -> Result<String, JsValue> {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let mut task = pin!(compute(21, move |value| {
        observed.fetch_add(1, Relaxed);
        Ok::<_, ()>(value * 2)
    }));
    if !IS_WEB || calls.load(Relaxed) != 0 {
        return Err(JsValue::from_str(
            "compute must start on a later browser microtask",
        ));
    }
    if !task
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending()
        || calls.load(Relaxed) != 0
    {
        return Err(JsValue::from_str(
            "an immediate first poll ran the callback",
        ));
    }
    if !matches!(task.await, Ok(42)) || calls.load(Relaxed) != 1 {
        return Err(JsValue::from_str(
            "await did not return 42 after one callback",
        ));
    }

    let observed = Arc::clone(&calls);
    drop(compute((), move |_| {
        observed.fetch_add(1, Relaxed);
        Ok::<_, ()>(())
    }));
    if calls.load(Relaxed) != 1 {
        return Err(JsValue::from_str("a detached callback ran synchronously"));
    }
    let error = compute((), |_| Err::<(), _>("callback error")).await;
    if calls.load(Relaxed) != 2 || !matches!(error, Err(ComputeError::Callback("callback error"))) {
        return Err(JsValue::from_str(
            "detached compute did not run once or error was lost",
        ));
    }

    let local_work = ComputeOptions::default().spawn_async(17, |value| async move {
        let value = Rc::new(value);
        let mut polled = false;
        poll_fn(|context| {
            if !polled {
                polled = true;
                context.waker().wake_by_ref();
                return Poll::Pending;
            }
            Poll::Ready(())
        })
        .await;
        Ok::<_, ()>(*value + 1)
    });
    if !matches!(local_work.await, Ok(18)) {
        return Err(JsValue::from_str(
            "a pending local async callback lost its wake",
        ));
    }
    Ok("deferred result, detached callback, typed error, and pending local future".into())
}

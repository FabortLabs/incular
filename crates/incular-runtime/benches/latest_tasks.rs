//! 1,000 requests for one preview, each replacing the one before it, as when
//! a user types quickly: how many jobs run, how much input they hold, how
//! often the UI thread wakes and how long the newest result takes. `spawn`
//! cancels the earlier task of a blocking pool; `latest` uses `LatestTasks`.
//! Prints `metric=value` pairs that `scripts/bench.py` records. They depend on
//! the machine's cores and load.
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use incular_core::{Color, Size};
use incular_runtime::{Application, LatestTasks, RuntimeWake, TaskHandle};
use incular_widgets::Widget;

const REQUESTS: usize = 1_000;
const INPUT_BYTES: usize = 64 * 1024;

#[derive(Default)]
struct Wakes(AtomicU64);

impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Relaxed);
    }
}

#[derive(Default)]
struct Work {
    held: AtomicUsize,
    held_peak: AtomicUsize,
    running: AtomicUsize,
    running_peak: AtomicUsize,
    ran: AtomicUsize,
}

/// The input of one job, counted while it is alive.
struct Input(Vec<u8>, Arc<Work>);

impl Input {
    fn new(request: usize, work: &Arc<Work>) -> Self {
        let held = work.held.fetch_add(INPUT_BYTES, Relaxed) + INPUT_BYTES;
        work.held_peak.fetch_max(held, Relaxed);
        Self(vec![request as u8; INPUT_BYTES], work.clone())
    }

    /// About a millisecond of work.
    fn preview(&self) -> u64 {
        let running = self.1.running.fetch_add(1, Relaxed) + 1;
        self.1.running_peak.fetch_max(running, Relaxed);
        self.1.ran.fetch_add(1, Relaxed);
        let sum = (0..32).fold(0_u64, |sum, round| {
            self.0.iter().fold(sum ^ round, |sum, &byte| {
                std::hint::black_box(sum.wrapping_mul(31).wrapping_add(u64::from(byte)))
            })
        });
        self.1.running.fetch_sub(1, Relaxed);
        sum
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.1.held.fetch_sub(INPUT_BYTES, Relaxed);
    }
}

fn measure(name: &str, latest: bool) {
    let previews = LatestTasks::new(2);
    let mounted = previews.clone();
    let mut runtime = Application::new(move |_| {
        mounted.mount();
        Widget::box_(Size::new(1., 1.), Color::WHITE)
    })
    .expect("application")
    .into_runtime();
    let wakes = Arc::new(Wakes::default());
    runtime.set_wake_handler(wakes.clone());
    let work = Arc::new(Work::default());
    let answers = Rc::new(Cell::new((0_u32, 0)));
    let mut before: Option<TaskHandle> = None;
    let start = Instant::now();
    for request in 1..=REQUESTS {
        let input = Input::new(request, &work);
        let answers = answers.clone();
        let show = move || answers.set((answers.get().0 + 1, request));
        if latest {
            previews
                .run_blocking((), move |_| input.preview(), move |_, _| show())
                .expect("mounted");
        } else {
            let handle = runtime
                .spawner()
                .spawn_blocking(move || input.preview(), move |_, _| show());
            if let Some(before) = before.replace(handle) {
                before.cancel();
            }
        }
        runtime.process_runtime_work();
        // A key press every 100 microseconds.
        std::thread::sleep(Duration::from_micros(100));
    }
    let asked = Instant::now();
    while answers.get().1 != REQUESTS {
        runtime.process_runtime_work();
        std::thread::yield_now();
    }
    let newest = asked.elapsed();
    while work.held.load(Relaxed) != 0 || runtime.runtime_diagnostics().active_tracked_tasks != 0 {
        runtime.process_runtime_work();
        std::thread::yield_now();
    }
    println!(
        "{name}_ran={} {name}_running_peak={} {name}_input_bytes_peak={} {name}_answers={} \
         {name}_wakes={} {name}_newest_us={} {name}_total_ms={}",
        work.ran.load(Relaxed),
        work.running_peak.load(Relaxed),
        work.held_peak.load(Relaxed),
        answers.get().0,
        wakes.0.load(Relaxed),
        newest.as_micros(),
        start.elapsed().as_millis(),
    );
}

fn main() {
    measure("spawn", false);
    measure("latest", true);
}

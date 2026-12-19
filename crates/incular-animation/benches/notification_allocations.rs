//! Retained listener storage and steady-state dispatch costs.
use incular_animation::{AnimationController, AnimationStatus, LazyAnimationListeners};
use incular_core::{
    memory::{CountingAllocator, heap_stats},
    reactivity::DependencySource,
};
use std::{hint::black_box, rc::Rc, time::Duration};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn measure(name: &str, count: usize, mut dispatch: impl FnMut()) {
    dispatch();
    let before = heap_stats().unwrap();
    for _ in 0..1000 {
        dispatch();
    }
    let calls = heap_stats().unwrap().total_allocations - before.total_allocations;
    println!("{name}_{count}_allocations={calls}");
}

fn main() {
    for count in [0, 1, 8, 128] {
        let mut tokens = Vec::with_capacity(count);
        let before = heap_stats().unwrap_or_default();
        let source = DependencySource::default();
        for i in 0..count {
            tokens.push(source.subscribe(i, move || {
                black_box(i);
            }));
        }
        let bytes = heap_stats().unwrap().live_bytes - before.live_bytes;
        println!("source_{count}_bytes={bytes}");
        measure("notify", count, || source.notify());

        let controller = AnimationController::new(Duration::from_secs(1));
        let lazy = LazyAnimationListeners::new(|| {}, || {});
        for i in 0..count {
            controller.add_listener(move |value| {
                black_box((i, value));
            });
            controller.add_status_listener(move |status| {
                black_box((i, status));
            });
            lazy.add_listener(Rc::new(move || {
                black_box(i);
            }));
            lazy.add_status_listener(Rc::new(move |status| {
                black_box((i, status));
            }));
        }
        let mut value = 0.;
        measure("controller", count, || {
            value = 1. - value;
            controller.set_value(value);
        });
        measure("lazy_value", count, || {
            assert!(lazy.notify_listeners().is_empty());
        });
        measure("lazy_status", count, || {
            assert!(
                lazy.notify_status_listeners(AnimationStatus::Completed)
                    .is_empty()
            );
        });
    }
}

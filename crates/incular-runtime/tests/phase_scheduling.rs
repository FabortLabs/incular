//! Count phase entries at their tracing boundaries, not render visits inside a phase.
use incular_config::Constraints;
use incular_core::time::Instant;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{Widget, internal::TranslationController};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

const PHASES: [&str; 5] = [
    "incular.build",
    "incular.layout",
    "incular.composite",
    "incular.semantics",
    "incular.paint",
];

#[derive(Default, Clone)]
struct Entries(Arc<Mutex<[usize; 5]>>);
impl Subscriber for Entries {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        PHASES.contains(&meta.name())
    }
    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        Id::from_u64(
            1 + PHASES
                .iter()
                .position(|name| *name == attrs.metadata().name())
                .unwrap() as u64,
        )
    }
    fn enter(&self, id: &Id) {
        self.0.lock().unwrap()[id.into_u64() as usize - 1] += 1;
    }
    fn exit(&self, _: &Id) {}
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}
}

fn bounds(side: f32) -> Constraints {
    Constraints::tight(Size::new(side, side))
}
fn tile() -> Widget {
    Widget::box_(Size::new(40., 40.), Color::WHITE)
}

#[test]
fn scheduled_phase_entries() {
    const N: usize = 64;
    let entries = Entries::default();
    let take = || std::mem::take(&mut *entries.0.lock().unwrap());
    tracing::subscriber::with_default(entries.clone(), || {
        let mut rt = Runtime::new(tile()).unwrap();
        rt.set_platform_semantics_enabled(true);
        let (first, _) = rt.run_frame(bounds(40.)).unwrap();
        let root = rt.tree().root().unwrap();
        take();
        for _ in 0..N {
            rt.request_frame();
            let (scene, _) = rt.run_frame(bounds(40.)).unwrap();
            assert!(first.shares_buffer(&scene));
        }
        let idle = take();
        for i in 0..N {
            let _ = rt.handle_input(InputEvent::Pointer {
                phase: PointerPhase::Move,
                position: Offset::new(5., (i % 36) as f32),
            });
            let (scene, _) = rt.run_frame(bounds(40.)).unwrap();
            assert!(first.shares_buffer(&scene));
        }
        let input = take();
        for _ in 0..N {
            rt.tree_mut().mark_paint(root).unwrap();
            assert!(
                rt.run_frame(bounds(40.))
                    .unwrap()
                    .1
                    .repainted_render_objects
                    > 0
            );
        }
        let paint = take();
        for _ in 0..N {
            assert!(rt.mark_needs_semantics_update(root));
            rt.run_frame(bounds(40.)).unwrap();
        }
        let semantics = take();
        for i in 0..N {
            let side = 41. + i as f32;
            assert!(
                rt.run_frame(bounds(side))
                    .unwrap()
                    .1
                    .laid_out_render_objects
                    > 0
            );
            assert_eq!(rt.tree().root_layout_size(), Some(Size::new(side, side)));
        }
        let resize = take();
        rt.schedule_update(root, Widget::box_(Size::new(80., 80.), Color::BLACK))
            .unwrap();
        assert_eq!(rt.run_frame(bounds(80.)).unwrap().1.updated_elements, 1);
        let update = take();
        let controller = TranslationController::new();
        let mut moving = Runtime::new(Widget::translate(controller.clone(), tile())).unwrap();
        moving.set_platform_semantics_enabled(true);
        let start = Instant::now();
        moving.run_frame_at(bounds(40.), start).unwrap();
        controller.animate_to(Offset::new(50., 0.), Duration::from_millis(1000), start);
        take();
        for i in 1..=N {
            let (_, stats) = moving
                .run_frame_at(bounds(40.), start + Duration::from_millis(i as u64 * 10))
                .unwrap();
            assert!(stats.composited > 0 && stats.requested_another_frame);
        }
        let animation = take();
        eprintln!(
            "idle {idle:?}, input {input:?}, paint {paint:?}, semantics {semantics:?}, resize {resize:?}, update {update:?}, animation {animation:?}"
        );
        assert_eq!(idle, [0; 5]);
        assert_eq!(input, [0; 5]);
        // A general paint mark can also affect hover/focus semantics.
        assert_eq!(paint, [0, 0, 0, N, N]);
        assert_eq!(semantics, [0, 0, 0, N, 0]);
        assert_eq!(resize, [0, N, 0, N, N]);
        assert_eq!(update[0], 1);
        assert_eq!(animation, [0, 0, N, N, 0]);

        // No accessibility owner: geometry moves and paint requests no
        // longer have a semantic graph to refresh.
        moving.set_platform_semantics_enabled(false);
        rt.set_platform_semantics_enabled(false);
        for i in 1..=N {
            moving
                .run_frame_at(
                    bounds(40.),
                    start + Duration::from_millis(640 + i as u64 * 5),
                )
                .unwrap();
        }
        assert_eq!(take(), [0, 0, N, 0, 0]);
        for _ in 0..N {
            rt.tree_mut().mark_paint(root).unwrap();
            rt.run_frame(bounds(80.)).unwrap();
        }
        assert_eq!(take(), [0, 0, 0, 0, N]);
    });
}

#[test]
fn callbacks_recheck_builder_demand_per_view_and_per_frame() {
    use incular_animation::{add_post_frame_callback, schedule_frame_callback};
    use incular_runtime::Signal;
    use std::{cell::Cell, rc::Rc};
    let value = Signal::new(40_f32);
    let mut views = [Runtime::new(tile()).unwrap(), Runtime::new(tile()).unwrap()];
    let seen = [Rc::new(Cell::new(0.)), Rc::new(Cell::new(0.))];
    for (rt, observed) in views.iter_mut().zip(&seen) {
        let observed = observed.clone();
        let read = value.clone();
        rt.register_builder(rt.tree().root().unwrap(), move || {
            let side = read.get();
            observed.set(side);
            Widget::box_(Size::new(side, side), Color::WHITE)
        })
        .unwrap();
        rt.run_frame(bounds(40.)).unwrap();
    }
    let before = value.clone();
    let _ = schedule_frame_callback(move |_| {
        before.set(30.);
    });
    add_post_frame_callback(move |_| {
        value.set(20.);
    });
    let (_, first) = views[0].run_frame(bounds(40.)).unwrap();
    assert_eq!(first.updated_elements, 1);
    assert_eq!(seen[0].get(), 30.);
    assert_eq!(seen[1].get(), 40.);
    for (rt, observed) in views.iter_mut().rev().zip(seen.iter().rev()) {
        assert!(rt.frame_requested());
        assert_eq!(rt.run_frame(bounds(40.)).unwrap().1.updated_elements, 1);
        assert_eq!(observed.get(), 20.);
        assert_eq!(rt.run_frame(bounds(40.)).unwrap().1.updated_elements, 0);
    }
}

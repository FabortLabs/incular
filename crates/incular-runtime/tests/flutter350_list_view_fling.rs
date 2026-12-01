//! A real open ListView must advance on every scheduled fling frame.
use incular_config::{Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, SizedBox};
use std::time::Duration;

fn send(runtime: &mut Runtime, phase: PointerPhase, y: f32, when: Instant) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 0,
            kind: PointerDeviceKind::Touch,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
            phase,
            position: Offset::new(400., y),
        },
        when,
    );
}

#[test]
fn every_scheduled_twenty_millisecond_fling_frame_advances() {
    let scroll = ScrollController::new();
    let view =
        ListView::builder_unbounded(|_| SizedBox::new().height(10.)).controller(scroll.clone());
    let widget = Directionality::new(TextDirection::Ltr, view);
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(viewport, start).unwrap();
    send(&mut runtime, PointerPhase::Down, 300., start);

    // The pinned fixture drives a 200-pixel touch at 1,000 pixels/s:
    // fifty 4-pixel advances at 4 ms intervals. Its 16 ms pump budget
    // is crossed after every fifth sample.
    for sample in 0..=50_u64 {
        let when = start + Duration::from_millis(sample * 4);
        send(
            &mut runtime,
            PointerPhase::Move,
            300. - sample as f32 * 4.,
            when,
        );
        if (sample + 1) % 5 == 0 {
            runtime
                .run_frame_at(viewport, when + Duration::from_millis(4))
                .unwrap();
        }
    }
    let mut time = start + Duration::from_millis(204);
    send(&mut runtime, PointerPhase::Up, 100., time);
    assert_eq!(scroll.offset(), 200.);
    runtime.run_frame_at(viewport, time).unwrap();
    assert!(scroll.is_scrolling());
    let mut frames = 0;
    while scroll.is_scrolling() {
        assert!(frames < 300, "fling did not settle by six seconds");
        let last_offset = scroll.offset();
        time += Duration::from_millis(20);
        runtime.run_frame_at(viewport, time).unwrap();
        frames += 1;
        assert!(
            scroll.offset() > last_offset,
            "frame {frames}: {} after {last_offset}",
            scroll.offset(),
        );
    }
    assert!(frames > 1, "the sampled drag must produce a real fling");
}

use super::*;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{LayerTree, PaintCommand, SlotTiming};

#[test]
fn native_animation_skips_every_intermediate_tick_but_keeps_endpoint() {
    let mut tree = LayerTree::new();
    let mut content = DisplayList::new();
    let rect = Rect::from_origin_size(Offset::new(2., 2.), Size::new(4., 4.));
    content.push(PaintCommand::Rect {
        rect,
        color: Color::BLACK,
    });
    let picture = tree.create_picture(content, rect);
    let layer = tree.create_transform(Transform::IDENTITY);
    tree.set_children(layer, vec![picture]);
    tree.set_root(layer);
    let _ = tree.flatten();
    let now = Instant::now();
    let timing = SlotTiming::linear(now, Duration::from_secs(1));
    assert!(tree.animate_transform(layer, Transform::translation(Offset::new(8., 0.)), timing));
    let mut job = Job {
        window: WindowId::from_parts(1, 1),
        slot: Arc::new(std::sync::Mutex::new(None)),
        list: tree.flatten(),
        requests: FrameRequests::default(),
        scale_factor: 1.,
        submitted: 1,
        replay: Some(Replay {
            current: Arc::new(AtomicBool::new(true)),
            cadence: Duration::from_millis(16),
            due: now,
        }),
    };
    for (delegated, expected) in [(false, 63), (true, 1)] {
        let mut sample = now;
        let mut count = 0;
        while job.reschedule(sample, count == 0, delegated) {
            sample = job.replay.as_ref().unwrap().due;
            count += 1;
            assert!(count <= expected);
        }
        assert_eq!(sample, timing.end());
        assert_eq!(count, expected);
    }
}

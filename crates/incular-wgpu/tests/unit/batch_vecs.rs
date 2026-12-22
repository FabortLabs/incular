use super::*;

#[test]
fn burst_is_bounded_and_can_be_reclaimed_off_the_recording_thread() {
    let mut spares = std::thread::spawn(|| {
        let scope = ScratchScope::enter(Spares::default());
        for _ in 0..48 {
            recycle(Vec::with_capacity(1024));
        }
        // A second vector family shares the first family's envelope.
        SPARES.with_borrow_mut(|slot| {
            let s = slot.as_mut().unwrap();
            for _ in 0..MAX_SPARES {
                keep(&mut s.lines, &mut s.payload_bytes, Vec::with_capacity(1024));
            }
        });
        let isolated = ScratchScope::enter(Spares::default());
        assert_eq!(batch_list().capacity(), 0);
        assert_eq!(isolated.finish().bytes(), 0);
        assert!(batch_list().capacity() >= 1024);
        scope.finish()
    })
    .join()
    .unwrap();
    let before = spares.bytes();
    assert!(spares.payload_bytes <= MAX_PAYLOAD_BYTES);
    assert!(before > IDLE_PAYLOAD_BYTES);
    assert_eq!(spares.trim_idle(), before - spares.bytes());
    assert!(spares.payload_bytes <= IDLE_PAYLOAD_BYTES);
    let remaining = spares.bytes();
    assert!(remaining > 0, "small warm vectors survive");
    assert_eq!(spares.trim_idle(), 0);
}

#[test]
fn batches_of_a_similar_frame_get_their_own_vectors_back() {
    let scope = ScratchScope::enter(Spares::default());
    let rectangles = [512, 4, 64];
    let paths = [256, 2];
    let mut frame: Vec<DrawBatch> = rectangles
        .iter()
        .map(|&capacity| DrawBatch::Rectangles {
            clip: crate::ClipState::Unbounded,
            instances: Vec::with_capacity(capacity),
            bounds: crate::render_plan::BatchBounds::UNKNOWN,
        })
        .collect();
    let path = incular_rendering::Path::builder().build();
    let instance: GpuPathInstance = bytemuck::Zeroable::zeroed();
    frame.extend(paths.iter().map(|&capacity| DrawBatch::Path {
        clip: crate::ClipState::Unbounded,
        key: crate::PathMeshKey {
            path: path.id(),
            kind: crate::PathMeshKind::HardEdgeRect,
        },
        gradient: None,
        instance,
        more: Vec::with_capacity(capacity),
        filter: None,
        bounds: crate::render_plan::BatchBounds::UNKNOWN,
    }));
    recycle(frame);
    let taken = rectangles.map(|_| take(|spares| &mut spares.rectangles).capacity());
    assert_eq!(taken, rectangles);
    assert_eq!(paths.map(|_| super::paths().capacity()), paths);
    assert_eq!(super::paths().capacity(), 0, "nothing is left to take");
    scope.finish();
}

use super::*;

#[test]
fn packed_affine_slots_keep_the_ordering_barrier_at_the_last_index() {
    use bytemuck::Zeroable;

    // A translation preserves this gap. A future downscale can close it,
    // so an affine draw cannot cross the differently clipped middle draw.
    let count = |slot| {
        let mut batches = Vec::new();
        let mut rect = GpuRRectInstance::zeroed();
        rect.affine = [1., 0., 0., 1.];
        rect.color = [255; 4];
        rect.set_mode(3);
        rect.set_slot(slot);
        rect.set_coverage(2);
        assert_eq!(rect.draw_slot(), slot);
        assert_eq!(rect.slot, u16::MAX);
        assert_eq!(rect.flags & 0x7fff, 0x203);
        for x in [0., 30., 60.] {
            rect.rect = [x, 0., 10., 10.];
            let clip = if x == 30. {
                ClipState::Rect(ClipRect::hard(Rect::from_origin_size(
                    Offset::ZERO,
                    Size::new(100., 100.),
                )))
            } else {
                ClipState::Unbounded
            };
            append_rrect(&mut batches, clip, None, rect);
        }
        batches.len()
    };
    let last = u32::from(u16::MAX);
    assert_eq!(count(last), 2);
    assert_eq!(count(last | AFFINE_SLOT), 3);
}

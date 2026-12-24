use incular_core::memory::heap_stats;
use incular_core::{Arena, ArenaId};

#[test]
fn large_arena_limits_spare_capacity_and_preserves_cross_page_ids() {
    let before = heap_stats().unwrap().live_bytes;
    let mut arena = Arena::new();
    for i in 0..17_502 {
        arena.insert([i as u64; 16]);
    }
    let live = heap_stats().unwrap().live_bytes - before;
    // A slot holds a generation, the Option tag and a 128-byte value.
    assert!(live < 17_800 * 144 + 8192, "{live} retained bytes");
    let stale = ArenaId::from_parts(255, 0);
    assert_eq!(arena.remove(stale).unwrap()[0], 255);
    let fresh = arena.insert([999; 16]);
    assert_eq!(fresh.index(), stale.index());
    assert!(arena.get(stale).is_none());
    assert_eq!(
        arena
            .iter_slots(254..258)
            .map(|(_, value)| value[0])
            .collect::<Vec<_>>(),
        [254, 999, 256, 257]
    );
    assert_eq!(arena.iter_slots(usize::MAX..usize::MAX).count(), 0);
    assert_eq!(arena.iter_mut().count(), 17_502);
}

#[test]
fn empty_pages_release_payload_but_keep_recent_reuse_warm() {
    let before = heap_stats().unwrap().live_bytes;
    let mut arena = Arena::new();
    for i in 0..4096 {
        arena.insert([i as u64; 16]);
    }
    let full = heap_stats().unwrap().live_bytes - before;
    for i in 0..4096 {
        assert_eq!(
            arena.remove(ArenaId::from_parts(i, 0)).unwrap()[0],
            u64::from(i)
        );
    }
    assert!(heap_stats().unwrap().live_bytes - before < full / 4);
    // The counter is process-wide and the test runner's own thread sometimes
    // allocates meanwhile, so one undisturbed round is the proof.
    let allocations = || heap_stats().unwrap().total_allocations;
    let warm = (0..8).any(|_| {
        let start = allocations();
        for i in 0..4096 {
            let id = arena.insert([i; 16]);
            assert_eq!(arena.remove(id), Some([i; 16]));
        }
        allocations() == start
    });
    assert!(warm, "every round of inserts into a warm arena allocated");
}

#[test]
fn sparse_pages_and_partial_tail_restore_exact_generations() {
    let mut arena = Arena::new();
    for i in 0..1031 {
        arena.insert(i);
    }
    let old = ArenaId::from_parts(800, 0);
    assert_eq!(arena.remove(old), Some(800));
    let newer = arena.insert(800);
    let removed: Vec<_> = arena
        .iter()
        .filter_map(|(id, _)| matches!(id.index(), 256..=511 | 768..).then_some(id))
        .collect();
    for &id in removed.iter().rev() {
        assert_eq!(arena.remove(id), Some(id.index()));
    }
    assert_eq!(arena.iter_slots(774..1031).count(), 0);
    assert_eq!(arena.iter_slots(771..771).count(), 0);
    assert_eq!(
        arena
            .iter_slots(255..513)
            .map(|(id, _)| id.index())
            .collect::<Vec<_>>(),
        [255, 512]
    );
    for (id, value) in arena.iter_mut() {
        assert_eq!(id.index(), *value);
        *value += 1;
    }
    assert_eq!(arena.get(ArenaId::from_parts(512, 0)), Some(&513));
    for id in removed {
        assert!(arena.get_mut(id).is_none());
        assert_eq!(arena.remove(id), None);
        assert_eq!(
            arena.insert(id.index()),
            ArenaId::from_parts(id.index(), id.generation() + 1)
        );
        assert!(!arena.contains(id));
    }
    assert!(!arena.contains(old));
    assert!(!arena.contains(newer));
    assert_eq!(arena.insert(1031), ArenaId::from_parts(1031, 0));
    assert_eq!(arena.iter().count(), 1032);
}

#[test]
fn reactivated_warm_page_survives_another_page_emptying() {
    let mut arena = Arena::new();
    let ids: Vec<_> = (0..257).map(|i| arena.insert(i)).collect();
    assert_eq!(arena.remove(ids[256]), Some(256));
    let renewed = arena.insert(123);
    for &id in &ids[..256] {
        assert!(arena.remove(id).is_some());
    }
    assert_eq!(arena.get(renewed), Some(&123));
    assert_eq!(arena.iter().next(), Some((renewed, &123)));
}

#[test]
fn an_optional_id_is_as_small_as_an_id() {
    assert_eq!(size_of::<Option<ArenaId>>(), size_of::<ArenaId>());
    let last = ArenaId::from_parts(u32::MAX, ArenaId::MAX_GENERATION);
    assert_eq!(last.index(), u32::MAX);
    assert_eq!(last.generation(), ArenaId::MAX_GENERATION);
    assert_eq!(ArenaId::try_from_parts(0, u32::MAX), None);
    assert!(ArenaId::from_parts(3, 1) > ArenaId::from_parts(3, 0));
    assert_eq!(format!("{:?}", ArenaId::from_parts(3, 1)), "ArenaId(3, 1)");
}

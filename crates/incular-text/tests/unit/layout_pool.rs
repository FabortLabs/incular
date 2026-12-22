use super::*;
use crate::{TextLayoutOptions, TextStyle};

#[test]
fn lazy_pool_allocates_only_for_accepted_entries_and_actual_evictions() {
    let mut pool = LayoutPool::<Layout<()>>::new(0);
    let style = TextStyle::default();
    let key = |text| LayoutKey::new(text, &style, TextLayoutOptions::default(), 1);
    assert!(!pool.reserve(1));
    assert!(pool.reserve(LAYOUT_CACHE_CAPACITY.get() + 1));
    assert_eq!(pool.capacity(), LAYOUT_CACHE_CAPACITY.get() + 1);
    assert!(pool.get(&key("first")).is_none());
    assert!(pool.take(&mut key("first")).is_none());
    pool.put(key("first"), Layout::new());
    pool.clear();
    assert!(pool.entries.is_none());
    assert!(pool.evicted.is_none());

    pool.resize(NonZeroUsize::new(1).unwrap());
    pool.set_byte_budget(usize::MAX);
    pool.put(key("first"), Layout::new());
    assert!(pool.get(&key("first")).is_some());
    assert!(pool.evicted.is_none());
    pool.put(key("first"), Layout::new());
    assert!(pool.evicted.is_none(), "replacing a key does not evict it");

    pool.put(key("second"), Layout::new());
    assert!(pool.evicted.is_some());
    assert!(pool.take(&mut key("first")).is_none());
    assert_eq!(pool.capacity(), 2);
    assert_eq!(pool.growths, 1);
    assert!(pool.take(&mut key("second")).is_some());
    assert_eq!(pool.bytes(), 0);
    assert!(pool.evicted.is_some());
    pool.shrink(1);
    assert!(
        pool.evicted.is_none(),
        "decay drops history of the old working set"
    );
}

#[test]
fn decay_prunes_an_old_tail_without_narrowing_capacity_or_pinned_retention() {
    let mut pool = LayoutPool::<Layout<()>>::new(usize::MAX);
    let style = TextStyle::default();
    let key = |text| LayoutKey::new(text, &style, TextLayoutOptions::default(), 1);
    pool.resize(NonZeroUsize::new(8).unwrap());
    for text in ["a", "b", "c", "d", "e", "f", "g", "hot"] {
        pool.put(key(text), Layout::new());
    }
    pool.window = 4;
    assert!(pool.get(&key("hot")).is_some());

    pool.shrink(6);
    assert_eq!(pool.capacity(), 6);
    assert_eq!(pool.len(), 4);
    assert!(pool.get(&key("hot")).is_some());
    assert!(pool.get(&key("a")).is_none());

    pool.pin(3);
    pool.window = 8;
    pool.window_touched = 0;
    pool.shrink(3);
    assert_eq!(pool.len(), 3);
    assert!(pool.get(&key("hot")).is_some());
}

#[test]
fn an_emptied_pool_gives_its_tables_back() {
    let mut pool = LayoutPool::<Layout<()>>::new(usize::MAX);
    let style = TextStyle::default();
    let key = |text| LayoutKey::new(text, &style, TextLayoutOptions::default(), 1);
    pool.put(key("first"), Layout::new());
    pool.set_byte_budget(0);
    assert!(pool.entries.is_none());
    assert_eq!(pool.bytes(), 0);

    pool.set_byte_budget(usize::MAX);
    pool.put(key("second"), Layout::new());
    assert!(pool.get(&key("second")).is_some());
    assert!(
        pool.entries.as_ref().unwrap().cap() == LAYOUT_CACHE_CAPACITY,
        "a pool that grows its table still bounds its entries"
    );
}

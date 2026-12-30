use incular_core::memory::heap_stats;
use incular_core::reactivity::DependencySource;
use incular_core::{BuildContext, active_build_reads};

#[test]
fn one_source_fits_inline_and_larger_sets_deduplicate_and_unsubscribe() {
    let context = BuildContext::new();
    context.run(|| {});
    let sources = std::array::from_fn::<_, 12, _>(|_| DependencySource::default());
    let before = heap_stats().unwrap().total_allocations;
    context.run(|| sources[0].track());
    let calls = heap_stats().unwrap().total_allocations - before;
    assert!(calls <= 4, "{calls} requests recording one source");
    context.build(|_| {
        for _ in 0..2 {
            for source in &sources {
                source.track();
            }
        }
    });
    assert_eq!(context.dependency_count(), sources.len());
    assert!(sources.iter().all(|source| source.subscriber_count() == 1));
    sources[11].notify();
    assert!(context.take_dirty());
    context.clear_dependencies();
    assert!(sources.iter().all(|source| source.subscriber_count() == 0));
}

/// Beyond 32 sources a consumer keeps a table instead of a list.
#[test]
fn a_build_knows_what_it_has_read_apart_from_the_build_before() {
    for extra in [0, 40] {
        let context = BuildContext::new();
        let sources = std::array::from_fn::<_, 2, _>(|_| DependencySource::default());
        let more = Vec::from_iter((0..extra).map(|_| DependencySource::default()));
        for _ in 0..3 {
            context.build(|_| {
                assert!(!active_build_reads(&sources[0]));
                sources[0].track();
                more.iter().for_each(|source| {
                    source.track();
                });
                assert!(active_build_reads(&sources[0]));
                assert!(!active_build_reads(&sources[1]));
                sources[1].track();
            });
        }
        assert!(!active_build_reads(&sources[0]), "no build runs");
    }
}

/// A build may start another for its own consumer, which begins afresh. Both
/// may read nothing, and the outer one may read before or after it.
#[test]
fn a_build_inside_a_build_of_the_same_consumer_leaves_what_was_read_last() {
    let root = BuildContext::new();
    root.insert(1_u8);
    root.insert(2_u16);
    root.insert(3_u32);
    let context = root.child();

    context.build(|context| context.build(|_| ()));
    assert_eq!(context.dependency_count(), 0);

    context.build(|context| {
        context.build(|context| context.depend::<u8>());
        let _ = context.depend::<u16>();
    });
    assert_eq!(context.dependency_count(), 2);
    root.insert(10_u8);
    assert!(context.is_dirty());

    context.build(|context| {
        let _ = context.depend::<u32>();
        context.build(|_| ());
    });
    assert_eq!(context.dependency_count(), 0);

    context.build(|context| {
        context.build(|_| ());
        let _ = context.depend::<u32>();
    });
    assert_eq!(context.dependency_count(), 1);
    root.insert(20_u16);
    assert!(!context.is_dirty());
    root.insert(30_u32);
    assert!(context.is_dirty());
}

/// A scope keeps telling its readers about a value nobody read for a while,
/// and allocates nothing for a reader that comes back.
#[test]
fn a_value_read_again_after_its_last_reader_left_still_notifies() {
    let root = BuildContext::new();
    root.insert(1_u8);
    let read = |context: &BuildContext| context.build(|context| context.depend::<u8>());

    let first = root.for_related_consumer();
    assert_eq!(read(&first), Some(1));
    drop(first);
    root.insert(2_u8);
    assert!(!root.has_dirty_consumers());

    let second = root.for_related_consumer();
    let before = heap_stats().unwrap().total_allocations;
    assert_eq!(read(&second), Some(2));
    let calls = heap_stats().unwrap().total_allocations - before;
    assert!(calls <= 2, "{calls} requests reading a known value");
    root.insert(3_u8);
    assert!(second.is_dirty());
}

/// Guards dropped out of order can leave the scope of a consumer that is
/// gone, whose place another one may have taken.
#[test]
fn a_read_in_the_scope_of_a_consumer_that_is_gone_is_recorded_nowhere() {
    let root = BuildContext::new();
    root.insert(1_u8);
    let gone = root.for_related_consumer();
    let outer = gone.enter();
    let inner = root.enter();
    drop(outer);
    drop(gone);
    let replacement = root.for_related_consumer();
    assert_eq!(root.depend::<u8>(), Some(1));
    assert_eq!(replacement.dependency_count(), 0);
    root.insert(2_u8);
    assert!(!root.has_dirty_consumers());
    drop(inner);
}

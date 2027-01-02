use incular_core::{
    BuildContext,
    reactivity::{DependencySource, ReadOnlyGuard, Subscription, assert_mutation_allowed},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn nested_notification_sees_the_new_registration_but_the_outer_snapshot_does_not() {
    let source = DependencySource::default();
    let log = Rc::new(RefCell::new(Vec::new()));
    let added = Rc::new(RefCell::new(None));
    let first = source.subscribe(1, {
        let source = source.clone();
        let added = added.clone();
        let log = log.clone();
        move || {
            log.borrow_mut().push(1);
            if added.borrow().is_none() {
                let log = log.clone();
                *added.borrow_mut() = Some(source.subscribe(3, move || log.borrow_mut().push(3)));
                source.notify();
            }
        }
    });
    let second = source.subscribe(2, {
        let log = log.clone();
        move || log.borrow_mut().push(2)
    });
    source.notify();
    assert_eq!(log.take(), [1, 1, 2, 3, 2]);
    assert_eq!(source.subscribers::<i32>(), [1, 2, 3]);
    drop((first, second));
    source.notify();
    assert_eq!(log.take(), [3]);
    assert_eq!(source.subscribers::<i32>(), [3]);
    added.borrow_mut().take();
    assert_eq!(source.subscriber_count(), 0);
}

#[test]
fn dropping_a_pending_observer_during_notification_skips_it() {
    let source = DependencySource::default();
    let pending = Rc::new(RefCell::new(None::<Subscription>));
    let _first = source.subscribe((), {
        let pending = pending.clone();
        move || {
            pending.borrow_mut().take();
        }
    });
    let calls = Rc::new(Cell::new(0));
    *pending.borrow_mut() = Some(source.subscribe((), {
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    }));
    source.notify();
    assert_eq!(calls.get(), 0);
    assert_eq!(source.subscriber_count(), 1);
}

#[test]
fn context_replaces_branches_and_last_owner_releases_subscriptions() {
    let first = DependencySource::default();
    let second = DependencySource::default();
    let context = BuildContext::new();
    context.build(|_| {
        first.track();
        first.track();
    });
    assert_eq!(first.subscriber_count(), 1);
    context.build(|_| {
        second.track();
    });
    assert_eq!(first.subscriber_count(), 0);
    assert_eq!(second.subscriber_count(), 1);
    let clone = context.clone();
    drop(context);
    second.notify();
    assert!(clone.is_dirty());
    drop(clone);
    assert_eq!(second.subscriber_count(), 0);
}

#[test]
fn pure_scope_restores_mutation_permission_after_unwind() {
    let panic = std::panic::catch_unwind(|| {
        let _guard = ReadOnlyGuard::enter();
        assert_mutation_allowed();
    });
    assert!(panic.is_err());
    assert_mutation_allowed();
}

#[test]
fn rebuilding_during_dispatch_cancels_all_previous_source_edges() {
    use incular_core::{BuildContext, reactivity::DependencySource};
    let first = DependencySource::default();
    let second = DependencySource::default();
    let context = BuildContext::new();
    let _earlier = first.subscribe((), {
        let context = context.clone();
        let second = second.clone();
        move || {
            context.run(|| {
                second.track();
            })
        }
    });
    context.run(|| {
        first.track();
        second.track();
    });
    first.notify();
    assert!(!context.is_dirty());
    assert_eq!(context.dependency_count(), 1);
    second.notify();
    assert!(context.take_dirty());
    context.clear_dependencies();
    assert_eq!(second.subscriber_count(), 0);
}

#[test]
fn a_rebuild_during_dispatch_waits_for_the_next_notification() {
    use incular_core::{BuildContext, reactivity::DependencySource};
    let source = DependencySource::default();
    let context = BuildContext::new();
    let read = {
        let source = source.clone();
        move |context: &BuildContext| {
            context.run(|| {
                source.track();
            });
        }
    };
    let _earlier = source.subscribe((), {
        let (context, read) = (context.clone(), read.clone());
        move || read(&context)
    });
    read(&context);
    source.notify();
    assert!(!context.is_dirty(), "it already read the new value");
    let nested = DependencySource::default();
    let _outer = nested.subscribe((), {
        let source = source.clone();
        move || source.notify()
    });
    nested.notify();
    assert!(!context.is_dirty());
    drop(_earlier);
    nested.notify();
    assert!(context.take_dirty());
}

#[test]
fn inherited_chain_stops_at_first_rejection_but_retains_providers_already_seen() {
    #[derive(Clone, Copy)]
    struct Visible(bool);
    let outer = BuildContext::new().provide(Visible(true));
    let inner = outer.provide(Visible(false));
    let reader = inner.for_related_consumer();
    let read = || reader.build(|context| context.all_retained_inherited::<Visible>(|v| v.0));

    assert!(!read());
    assert_eq!(reader.dependency_count(), 1);
    outer.insert(Visible(false));
    assert!(!reader.is_dirty(), "never observed the outer provider");
    outer.insert(Visible(true));
    inner.insert(Visible(true));
    assert!(reader.take_dirty());
    assert!(read());
    assert_eq!(reader.dependency_count(), 2);
    inner.insert(Visible(false));
    assert!(reader.take_dirty());
    assert!(!read());
    assert_eq!(reader.dependency_count(), 2);
    outer.insert(Visible(false));
    assert!(reader.take_dirty(), "prior ancestor dependency survives");
    reader.clear_dependencies();
    assert_eq!(reader.dependency_count(), 0);
    outer.insert(Visible(true));
    inner.insert(Visible(true));
    assert!(!reader.is_dirty(), "rebind or detach drops all old edges");
}

#[test]
fn default_inherited_read_tracks_a_provider_appearing_at_the_root() {
    struct Visible(bool);
    let root = BuildContext::new();
    let child = root.child().for_related_consumer();
    let read = || child.build(|context| context.all_retained_inherited::<Visible>(|flag| flag.0));

    assert!(read(), "no provider is the neutral default");
    assert_eq!(child.dependency_count(), 1);
    root.insert(0_u8);
    assert!(!child.is_dirty(), "unrelated providers remain independent");
    root.insert(Visible(false));
    assert!(child.take_dirty());
    assert!(!read());
    child.clear_dependencies();
    root.insert(Visible(true));
    assert!(
        !child.is_dirty(),
        "a detached reader does not follow the old root"
    );
}

#[test]
fn inherited_projection_ignores_gate_handoffs_and_clears_all_subscriptions() {
    struct Enabled(bool);
    let outer = BuildContext::new().provide(Enabled(true));
    let inner = outer.provide(Enabled(false));
    let reader = inner.for_related_consumer();
    let read = || reader.build(|ctx| ctx.all_inherited_filtered::<Enabled, _>(|g| g.0));

    assert!(!read());
    assert_eq!(reader.dependency_count(), 2);
    outer.insert(Enabled(false));
    inner.insert(Enabled(true));
    assert!(!reader.is_dirty(), "the combined state never changed");
    outer.insert(Enabled(true));
    assert!(reader.take_dirty());
    assert!(read());
    inner.insert(Enabled(false));
    assert!(reader.take_dirty());
    reader.clear_dependencies();
    assert_eq!(reader.dependency_count(), 0);
    inner.insert(Enabled(true));
    assert!(!reader.is_dirty());
}

#[test]
fn retained_inherited_source_stays_subscribed_across_build_and_detaches_on_clear() {
    let source = DependencySource::default();
    let context = BuildContext::new();
    context.build(|context| {
        context.retain_inherited_source(&source);
        context.retain_inherited_source(&source);
    });
    assert_eq!(source.subscriber_count(), 1);
    assert_eq!(context.dependency_count(), 1);

    context.build(|_| {});
    assert_eq!(source.subscriber_count(), 1);
    source.notify();
    assert!(context.take_dirty());

    context.clear_dependencies();
    assert_eq!(source.subscriber_count(), 0);
    assert_eq!(context.dependency_count(), 0);
    source.notify();
    assert!(!context.take_dirty());
}

#[test]
fn a_scoped_dirty_drain_leaves_other_consumers_queued() {
    let root = BuildContext::new();
    let matching = root.for_related_consumer();
    let source = DependencySource::default();
    root.build(|_| source.track());
    matching.build(|_| source.track());
    source.notify();

    assert!(root.is_dirty());
    assert!(matching.is_dirty());
    assert_eq!(
        root.take_dirty_consumers_where(|owner| owner == matching.consumer_id()),
        vec![matching.consumer_id()],
    );
    assert!(!matching.is_dirty());
    assert!(root.is_dirty());
    assert_eq!(root.take_dirty_consumers(), vec![root.consumer_id()]);
    assert!(!root.has_dirty_consumers());
}

#[test]
fn untracked_reads_skip_the_enclosing_collector_until_the_guard_drops() {
    use incular_core::reactivity::TrackingGuard;
    let source = DependencySource::default();
    let seen = Rc::new(Cell::new(0));
    let _outer = TrackingGuard::enter({
        let seen = seen.clone();
        move |_| seen.set(seen.get() + 1)
    });
    assert!(source.track());
    assert_eq!(seen.get(), 1);
    {
        let _untracked = TrackingGuard::untracked();
        assert!(source.track(), "an untracked scope still collects reads");
        assert_eq!(seen.get(), 1, "into nothing");
    }
    assert!(source.track());
    assert_eq!(seen.get(), 2, "the outer collector is back");
}

#[test]
fn active_guard_keeps_only_its_consumer_alive_after_context_drop() {
    let build = BuildContext::new();
    let render = build.for_related_consumer();
    let build_input = DependencySource::default();
    let render_input = DependencySource::default();
    render.build(|_| render_input.track());

    let released = Rc::new(());
    let tracker_alive = Rc::downgrade(&released);
    build.install_dirty_notifier(move || {
        std::hint::black_box(&released);
    });

    let guard = build.enter();
    drop(build);
    build_input.track();
    assert_eq!(build_input.subscriber_count(), 1);
    drop(render);
    assert_eq!(render_input.subscriber_count(), 0);
    assert!(tracker_alive.upgrade().is_some());

    drop(guard);
    assert_eq!(build_input.subscriber_count(), 0);
    assert!(tracker_alive.upgrade().is_none());
}

/// The build and render consumers of an element, each observing a source.
fn observing_pair() -> (BuildContext, BuildContext, [DependencySource; 2]) {
    let build = BuildContext::new().for_related_consumer();
    let render = build.for_paired_consumer(&build);
    let sources = [DependencySource::default(), DependencySource::default()];
    build.build(|_| sources[0].track());
    render.build(|_| sources[1].track());
    (build, render, sources)
}

#[test]
fn paired_consumers_observe_apart_and_end_with_the_last_context() {
    let (build, render, [build_input, render_input]) = observing_pair();
    assert_ne!(build.consumer_id(), render.consumer_id());
    assert_eq!(
        render.consumer_id().first_of_pair(),
        build.consumer_id(),
        "one entry finds both"
    );

    render_input.notify();
    assert!(render.is_dirty());
    assert!(!build.is_dirty(), "the other consumer read something else");

    build.clear_dependencies();
    assert_eq!(build_input.subscriber_count(), 0);
    assert_eq!(render_input.subscriber_count(), 1);

    drop(build);
    assert_eq!(render_input.subscriber_count(), 1);
    drop(render);
    assert_eq!(render_input.subscriber_count(), 0);
}

#[test]
fn a_context_of_a_pair_is_no_larger_than_two_pointers() {
    // Every element holds two of them.
    assert_eq!(size_of::<BuildContext>(), 2 * size_of::<usize>());

    let (build, render, sources) = observing_pair();
    let clones = (build.clone(), render.clone());
    assert_eq!(clones.0.consumer_id(), build.consumer_id());
    assert_eq!(clones.1.consumer_id(), render.consumer_id());
    drop((build, render));
    for source in &sources {
        assert_eq!(source.subscriber_count(), 1, "a clone keeps the pair");
    }
    drop(clones);
    for source in &sources {
        assert_eq!(source.subscriber_count(), 0);
    }
}

#[test]
fn retiring_a_pair_ends_both_consumers_despite_a_surviving_clone() {
    let (build, render, [build_input, render_input]) = observing_pair();
    let survivor = render.clone();
    BuildContext::retire_pair(build, render);
    assert_eq!(build_input.subscriber_count(), 0);
    assert_eq!(render_input.subscriber_count(), 0);
    assert!(!survivor.is_dirty());

    let (build, render, [build_input, render_input]) = observing_pair();
    BuildContext::retire_pair(build, render);
    assert_eq!(build_input.subscriber_count(), 0);
    assert_eq!(render_input.subscriber_count(), 0);
}

#[test]
fn environment_values_drop_before_dirty_notifier_captures() {
    struct Capture {
        order: Rc<RefCell<Vec<&'static str>>>,
        label: &'static str,
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            self.order.borrow_mut().push(self.label);
        }
    }

    let order = Rc::new(RefCell::new(Vec::new()));
    let context = BuildContext::new();
    let notifier = Capture {
        order: order.clone(),
        label: "notifier",
    };
    context.install_dirty_notifier(move || {
        std::hint::black_box(&notifier);
    });
    let scope = context.provide(Capture {
        order: order.clone(),
        label: "environment",
    });
    drop(context);
    assert!(order.borrow().is_empty());
    drop(scope);
    assert_eq!(*order.borrow(), ["environment", "notifier"]);
}

#[test]
fn many_observers_keep_registration_order_through_scattered_removals() {
    let source = DependencySource::default();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let subscribe = |id: usize| {
        let calls = calls.clone();
        source.subscribe(id, move || calls.borrow_mut().push(id))
    };
    let mut held: Vec<_> = (0..100).map(|id| (id, subscribe(id))).collect();
    // Removes from the front, back and middle, with additions in between.
    let mut next = 100;
    for step in 0..95 {
        let at = [0, held.len() - 1, held.len() / 2][step % 3];
        drop(held.remove(at));
        if step % 10 == 0 {
            held.push((next, subscribe(next)));
            next += 1;
        }
        let expected: Vec<_> = held.iter().map(|(id, _)| *id).collect();
        assert_eq!(source.subscriber_count(), expected.len());
        assert_eq!(source.subscribers::<usize>(), expected);
        calls.borrow_mut().clear();
        source.notify();
        assert_eq!(*calls.borrow(), expected);
    }
    held.clear();
    assert_eq!(source.subscriber_count(), 0);
    let one = subscribe(next);
    assert_eq!(source.subscribers::<usize>(), [next]);
    drop(one);
}

#[test]
fn a_consumer_of_many_sources_observes_each_once() {
    let context = BuildContext::new();
    let sources: Vec<_> = (0..200).map(|_| DependencySource::default()).collect();
    for count in [31, 32, 33, 200, 5] {
        context.run(|| {
            for source in sources[..count].iter().chain(&sources[..count]) {
                source.track();
            }
        });
        assert_eq!(context.dependency_count(), count);
        for (index, source) in sources.iter().enumerate() {
            assert_eq!(source.subscriber_count(), usize::from(index < count));
            source.notify();
            assert_eq!(context.take_dirty(), index < count);
        }
    }
}

#[test]
fn a_rebuild_observes_only_what_it_has_read() {
    let context = BuildContext::new();
    let sources: Vec<_> = (0..3).map(|_| DependencySource::default()).collect();
    let track_all = || {
        for source in &sources {
            source.track();
        }
    };
    context.run(track_all);
    context.run(|| {
        assert_eq!(context.dependency_count(), 0);
        // The build before read every source; this one has read none yet.
        sources[2].notify();
        assert!(!context.is_dirty());
        sources[2].track();
        sources[2].track();
        assert_eq!(context.dependency_count(), 1);
        sources[0].notify();
        assert!(!context.is_dirty());
        sources[2].notify();
        assert!(context.is_dirty());
        sources[0].track();
    });
    assert!(context.take_dirty());
    let subscribers: Vec<_> = sources.iter().map(|it| it.subscriber_count()).collect();
    assert_eq!(subscribers, [1, 0, 1]);
    sources[1].notify();
    assert!(!context.is_dirty());
}

#[test]
fn a_rebuild_that_unwinds_or_nests_keeps_only_its_own_reads() {
    let context = BuildContext::new();
    let sources: Vec<_> = (0..40).map(|_| DependencySource::default()).collect();
    let observed = || {
        let counts = sources.iter().enumerate();
        counts
            .filter(|(_, source)| source.subscriber_count() > 0)
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    context.run(|| {
        sources[..3]
            .iter()
            .for_each(|source| assert!(source.track()))
    });
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.run(|| {
            sources[1].track();
            std::panic::resume_unwind(Box::new(()));
        });
    }));
    assert!(unwound.is_err());
    assert_eq!(observed(), [1]);

    // The inner build starts over; the outer one goes on after it.
    context.run(|| {
        sources[1].track();
        context.run(|| sources[4].track());
        sources[5].track();
    });
    assert_eq!(observed(), [4, 5]);

    // Clearing in the middle of a build forgets what was read before.
    context.run(|| {
        sources[5].track();
        context.clear_dependencies();
        sources[6].track();
    });
    assert_eq!(observed(), [6]);

    // Growing into a table drops the unread registration too.
    context.run(|| {
        sources[7..]
            .iter()
            .for_each(|source| assert!(source.track()))
    });
    assert_eq!(observed(), (7..40).collect::<Vec<_>>());
}

#[test]
fn a_consumer_starts_without_the_subscriptions_of_one_that_ended() {
    let root = BuildContext::new();
    let source = DependencySource::default();
    let mut seen = vec![root.consumer_id()];
    for _ in 0..3 {
        let (first, second) = (root.for_related_consumer(), root.for_related_consumer());
        let paired = root.for_paired_consumer(&second);
        for context in [&first, &second, &paired] {
            assert!(!seen.contains(&context.consumer_id()), "identities are new");
            assert_eq!(context.dependency_count(), 0);
            assert!(!context.is_dirty());
            context.retain_inherited_source(&source);
            seen.push(context.consumer_id());
        }
        source.notify();
        assert!(first.is_dirty() && second.is_dirty() && paired.is_dirty());
        assert!(!root.is_dirty());
        // The places come back in another order than they were given out.
        drop(first);
        assert_eq!(source.subscriber_count(), 2);
        drop((second, paired));
        assert_eq!(source.subscriber_count(), 0);
    }
    assert!(!root.has_dirty_consumers());
}

#[test]
fn a_cell_tells_observers_of_changes_after_they_came() {
    use incular_core::reactivity::ReactiveCell;

    let cell = ReactiveCell::new(1);
    *cell.borrow_mut() = 2;
    cell.notify();
    assert_eq!(cell.subscriber_count(), 0);

    let source = cell.source().clone();
    assert_eq!(cell.source().id(), source.id());
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let subscription = source.subscribe((), move || count.set(count.get() + 1));
    assert_eq!((calls.get(), cell.subscriber_count()), (0, 1));
    cell.notify();
    assert_eq!(calls.get(), 1);
    drop(subscription);
    cell.notify();
    assert_eq!((calls.get(), cell.subscriber_count()), (1, 0));
}

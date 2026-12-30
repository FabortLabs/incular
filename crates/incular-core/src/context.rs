//! Build contexts, inherited values, and dependency-aware signals.
//!
//! The context is deliberately scheduler agnostic. A runtime can associate a
//! [`ConsumerId`] with an element and use [`BuildContext::take_dirty`] to
//! enqueue it; core only records dependencies and reports invalidation.

use crate::IdGenerator;
use std::{
    any::{Any, TypeId},
    cell::{Cell, OnceCell, RefCell},
    fmt,
    hash::BuildHasher,
    rc::{Rc, Weak},
};

static NEXT_CONSUMER: IdGenerator = IdGenerator::new();
use crate::arena::{Arena, ArenaId};
use crate::fast_hash::{FastBuildHasher, FastHashMap, FastHashSet};
use crate::reactivity::{
    DependencySource, SourceRegistration, SubscriptionObserver, TrackingGuard,
};

fn next_revision(revision: u64) -> u64 {
    revision
        .checked_add(1)
        .expect("context dependency revision exhausted")
}

struct ConsumerSubscriptions {
    observer: SubscriptionObserver,
    sources: ObservedSources,
}

type Projections = smallvec::SmallVec<[(TypeId, ConsumerSubscriptions); 1]>;

/// The sources one consumer observes, told apart by address. A text element
/// alone reads a dozen inherited values, so scan a compact list before paying
/// for a hash table.
enum ObservedSources {
    Few(smallvec::SmallVec<[SourceRegistration; 2]>),
    Many(FastHashMap<usize, SourceRegistration>),
}

impl ObservedSources {
    const MAX_FEW: usize = 32;

    /// Registers `source`, or keeps the registration `collection` found from
    /// the consumer's last build.
    fn record(
        &mut self,
        source: &DependencySource,
        observer: &SubscriptionObserver,
        collection: Option<&mut Collection>,
    ) {
        let address = source.address();
        if let Self::Few(entries) = self {
            let read = collection.as_ref().map_or(entries.len(), |open| open.read);
            // A rebuild usually reads the same sources in the same order.
            let next = entries.get(read);
            let known = if next.is_some_and(|entry| entry.address() == address) {
                Some(read)
            } else {
                entries.iter().position(|entry| entry.address() == address)
            };
            if known.is_some_and(|index| index < read) {
                return;
            }
            if known.is_some() || read < Self::MAX_FEW {
                let index = known.unwrap_or_else(|| {
                    // A text reads eleven: grow to 6 and 12, not to 4, 8 and 16.
                    if entries.len() == entries.capacity() {
                        entries.reserve_exact(entries.len().max(4));
                    }
                    entries.push(observer.register(source));
                    entries.len() - 1
                });
                if let Some(open) = collection {
                    entries.swap(read, index);
                    open.read += 1;
                }
                return;
            }
            if let Some(open) = collection {
                open.unread.extend(entries.drain(read..));
            }
            let entries = entries.drain(..);
            *self = Self::Many(entries.map(|entry| (entry.address(), entry)).collect());
        }
        if let Self::Many(entries) = self {
            entries
                .entry(address)
                .or_insert_with(|| observer.register(source));
        }
    }

    /// Whether the source at `address` is among the first `read` entries of a
    /// list, or in the table.
    fn contains(&self, address: usize, read: usize) -> bool {
        match self {
            Self::Few(entries) => entries
                .iter()
                .take(read)
                .any(|entry| entry.address() == address),
            Self::Many(entries) => entries.contains_key(&address),
        }
    }

    /// Counts the entries [`Self::contains`] considers.
    fn count(&self, read: usize) -> usize {
        match self {
            Self::Few(entries) => entries.len().min(read),
            Self::Many(entries) => entries.len(),
        }
    }
}

/// A consumer's build in progress. Its registrations from the build before
/// stay in place, and the ones this build does not read again are dropped at
/// its end.
struct Collection {
    consumer: ConsumerId,
    /// How many leading entries of [`ObservedSources::Few`] were read so far.
    read: usize,
    /// Unread registrations moved out when the list became a table.
    unread: Vec<SourceRegistration>,
    /// The table of the build before. A build of so many sources starts a new
    /// list, but until it ends, its consumer still observes what it did.
    replaced: Option<ArenaId>,
    /// Whether the consumer had registrations when the build started or got
    /// one during it. Most builds have none and end without a lookup.
    registered: bool,
}

/// Ends the innermost [`Collection`] of `consumer`, on unwinding too.
struct CollectionGuard<'a> {
    tracker: &'a TrackerInner,
    consumer: Consumer,
}
impl Drop for CollectionGuard<'_> {
    fn drop(&mut self) {
        self.tracker.finish_collection(self.consumer);
    }
}

#[derive(Default)]
pub(crate) struct TrackerInner {
    consumers: RefCell<ConsumerSlots>,
    /// Builds in progress, innermost last.
    collections: RefCell<Vec<Collection>>,
    /// What each consumer's last build read, found through its
    /// [`ConsumerEntry`]. Consumers that read nothing have no place here.
    dependencies: RefCell<Arena<ConsumerSubscriptions>>,
    // Pinned inherited subscriptions survive a rebuild of the same element,
    // but are cleared on context rebind or unmount. Only opt-in readers pay
    // storage for these edges.
    retained_inherited: RefCell<FastHashMap<ConsumerId, smallvec::SmallVec<[DependencySource; 1]>>>,
    pinned_sources: RefCell<FastHashMap<ConsumerId, ConsumerSubscriptions>>,
    inherited_projections: RefCell<FastHashMap<ConsumerId, Projections>>,
    dirty: RefCell<FastHashSet<ConsumerId>>,
    /// What the host installed for the builds of its consumers.
    host: RefCell<Option<Rc<dyn Any>>>,
    on_first_dirty: OnceCell<Box<dyn Fn()>>,
}
impl TrackerInner {
    /// Free places in a consumer's list worth a reallocation to give back.
    const SPARE_SOURCES: usize = 4;

    /// Creates a consumer that lives as long as a context for it. The
    /// returned place counts as held by one.
    fn new_consumer(&self) -> ConsumerPlace {
        ConsumerPlace {
            slot: self.consumers.borrow_mut().insert(ConsumerId::new()),
            second: false,
        }
    }

    /// Counts another context for the consumer at `place`.
    fn retain_consumer(&self, place: ConsumerPlace) {
        let mut consumers = self.consumers.borrow_mut();
        let entry = consumers.live_mut(place.slot);
        entry.contexts = entry
            .contexts
            .checked_add(1)
            .expect("fewer than 2^32 contexts for one consumer");
    }

    /// Ends the subscriptions at `place` with the last context for it.
    fn release_consumer(&self, place: ConsumerPlace) {
        let ended = {
            let mut consumers = self.consumers.borrow_mut();
            let entry = consumers.live_mut(place.slot);
            entry.contexts -= 1;
            (entry.contexts == 0).then(|| consumers.remove(place.slot))
        };
        if let Some(entry) = ended {
            self.clear_pair(entry);
        }
    }

    fn consumer(&self, place: ConsumerPlace) -> Consumer {
        let first = self.consumers.borrow().live(place.slot).first;
        Consumer {
            id: if place.second {
                first.second_of_pair()
            } else {
                first
            },
            slot: place.slot,
        }
    }

    /// Ends the subscriptions of the consumers in `entry`, which was taken
    /// out of its place or no longer refers to them there.
    fn clear_pair(&self, entry: ConsumerEntry) {
        let [first, second] = entry.dependencies;
        self.clear(entry.first, first);
        if entry.paired {
            self.clear(entry.first.second_of_pair(), second);
        }
    }

    /// Where the dependencies of `consumer` are, if it has any.
    fn dependencies_of(&self, consumer: Consumer) -> Option<ArenaId> {
        let mut consumers = self.consumers.borrow_mut();
        *consumers.dependencies_mut(consumer)?
    }

    /// Like [`Self::dependencies_of`], for a caller that ends them.
    fn take_dependencies_of(&self, consumer: Consumer) -> Option<ArenaId> {
        let mut consumers = self.consumers.borrow_mut();
        consumers.dependencies_mut(consumer)?.take()
    }

    fn record_projection(
        self: &Rc<Self>,
        consumer: ConsumerId,
        projection: TypeId,
        providers: &[DependencySource],
        environment: &Rc<Environment>,
        initial: bool,
        project: impl Fn(&Environment) -> bool + 'static,
    ) {
        if providers.is_empty() {
            return;
        }
        let mut groups = self.inherited_projections.borrow_mut();
        let entries = groups.entry(consumer).or_default();
        if entries.iter().any(|(id, _)| *id == projection) {
            return;
        }
        let weak = Rc::downgrade(self);
        let origin = Rc::downgrade(environment);
        let current = Cell::new(initial);
        let observer = SubscriptionObserver::new(consumer, move |_| {
            let Some(environment) = origin.upgrade() else {
                return;
            };
            let next = project(&environment);
            if next != current.replace(next)
                && let Some(tracker) = weak.upgrade()
            {
                tracker.mark_dirty(consumer);
            }
        });
        let mut sources = ObservedSources::Few(smallvec::SmallVec::new());
        for source in providers {
            sources.record(source, &observer, None);
        }
        entries.push((projection, ConsumerSubscriptions { observer, sources }));
    }

    pub(crate) fn record_source(self: &Rc<Self>, consumer: Consumer, source: &DependencySource) {
        let mut consumers = self.consumers.borrow_mut();
        // A guard dropped out of order can leave the scope of a consumer
        // whose contexts are all gone.
        let Some(place) = consumers.dependencies_mut(consumer) else {
            return;
        };
        let mut dependencies = self.dependencies.borrow_mut();
        let place = *place.get_or_insert_with(|| {
            let weak = Rc::downgrade(self);
            dependencies.insert(ConsumerSubscriptions {
                observer: SubscriptionObserver::new(consumer.id, move |source| {
                    if let Some(tracker) = weak.upgrade()
                        && !tracker.is_unread(consumer, source)
                    {
                        tracker.mark_dirty(consumer.id);
                    }
                }),
                sources: ObservedSources::Few(smallvec::SmallVec::new()),
            })
        });
        let subscriptions = dependencies
            .get_mut(place)
            .expect("a consumer refers to dependencies it has");
        let mut collections = self.collections.borrow_mut();
        let mut open = collections
            .iter_mut()
            .rev()
            .find(|open| open.consumer == consumer.id);
        if let Some(open) = &mut open {
            open.registered = true;
        }
        subscriptions
            .sources
            .record(source, &subscriptions.observer, open);
    }

    /// Records a source that stays observed across rebuilds.
    fn pin_source(self: &Rc<Self>, consumer: ConsumerId, source: &DependencySource) {
        let mut subscriptions = self.pinned_sources.borrow_mut();
        let subscriptions = subscriptions.entry(consumer).or_insert_with(|| {
            let weak = Rc::downgrade(self);
            ConsumerSubscriptions {
                observer: SubscriptionObserver::new(consumer, move |_| {
                    if let Some(tracker) = weak.upgrade() {
                        tracker.mark_dirty(consumer);
                    }
                }),
                sources: ObservedSources::Few(smallvec::SmallVec::new()),
            }
        });
        subscriptions
            .sources
            .record(source, &subscriptions.observer, None);
    }

    /// How many sources the running build of `consumer` has read, if one is.
    fn read_so_far(&self, consumer: ConsumerId) -> Option<usize> {
        let collections = self.collections.borrow();
        let open = collections.iter().rfind(|open| open.consumer == consumer);
        open.map(|open| open.read)
    }

    /// Whether `source` is registered only from the build before the running
    /// one, which has not read it.
    fn is_unread(&self, consumer: Consumer, source: usize) -> bool {
        self.read_so_far(consumer.id).is_some_and(|read| {
            self.dependencies_of(consumer).is_none_or(|place| {
                self.dependencies
                    .borrow()
                    .get(place)
                    .is_none_or(|group| !group.sources.contains(source, read))
            })
        })
    }

    fn retain_inherited(self: &Rc<Self>, consumer: Consumer, source: &DependencySource) {
        let mut retained = self.retained_inherited.borrow_mut();
        let sources = retained.entry(consumer.id).or_default();
        if !sources.iter().any(|known| known.id() == source.id()) {
            sources.push(source.clone());
        }
        drop(retained);
        self.record_source(consumer, source);
    }

    /// Starts collecting what a build of `consumer` reads.
    fn recollect(self: &Rc<Self>, consumer: Consumer) -> CollectionGuard<'_> {
        self.take_dirty(consumer.id);
        self.clear_projections(consumer.id);
        let place = self.dependencies_of(consumer);
        let is_table = place.is_some_and(|place| {
            let mut dependencies = self.dependencies.borrow_mut();
            let group = dependencies
                .get_mut(place)
                .expect("a consumer refers to dependencies it has");
            group.observer.renew();
            matches!(group.sources, ObservedSources::Many(_))
        });
        self.collections.borrow_mut().push(Collection {
            consumer: consumer.id,
            read: 0,
            unread: Vec::new(),
            replaced: is_table
                .then(|| self.take_dependencies_of(consumer))
                .flatten(),
            registered: place.is_some(),
        });
        let guard = CollectionGuard {
            tracker: self,
            consumer,
        };
        let retained = self.retained_inherited.borrow();
        if !retained.is_empty()
            && let Some(sources) = retained.get(&consumer.id)
        {
            for source in sources {
                self.record_source(consumer, source);
            }
        }
        drop(retained);
        guard
    }

    /// Drops the registrations the finished build did not read again.
    fn finish_collection(&self, consumer: Consumer) {
        {
            let mut collections = self.collections.borrow_mut();
            if collections
                .last()
                .is_some_and(|open| open.consumer == consumer.id && !open.registered)
            {
                collections.pop();
                return;
            }
        }
        let mut unread = smallvec::SmallVec::<[SourceRegistration; 4]>::new();
        let replaced;
        {
            let mut collections = self.collections.borrow_mut();
            let innermost = collections
                .iter()
                .rposition(|open| open.consumer == consumer.id)
                .expect("every collection ends once");
            let mut finished = collections.remove(innermost);
            unread.extend(finished.unread.drain(..));
            replaced = finished.replaced;
            let mut dependencies = self.dependencies.borrow_mut();
            let mut read = 0;
            if let Some(place) = self.dependencies_of(consumer)
                && let Some(group) = dependencies.get_mut(place)
                && let ObservedSources::Few(entries) = &mut group.sources
            {
                unread.extend(entries.drain(finished.read..));
                read = entries.len();
                if read == 0 {
                    dependencies.remove(place);
                    self.take_dependencies_of(consumer);
                } else if entries.spilled() && entries.capacity() - read >= Self::SPARE_SOURCES {
                    // The list outlives this build, and the next one usually
                    // reads as much.
                    entries.shrink_to_fit();
                }
            }
            // An outer build of the same consumer continues after this one.
            for outer in &mut *collections {
                if outer.consumer == consumer.id {
                    outer.read = read;
                    outer.registered = true;
                    unread.extend(outer.unread.drain(..));
                }
            }
        }
        self.release_dependencies(replaced);
    }

    /// Ends every subscription of `consumer`, whose dependencies the caller
    /// took from its entry.
    fn clear(&self, consumer: ConsumerId, dependencies: Option<ArenaId>) {
        take_entry(&self.retained_inherited, consumer);
        take_entry(&self.pinned_sources, consumer);
        self.take_dirty(consumer);
        self.release_unread(consumer);
        self.release_dependencies(dependencies);
        self.clear_projections(consumer);
    }

    fn release_dependencies(&self, place: Option<ArenaId>) {
        if let Some(place) = place {
            let ended = self.dependencies.borrow_mut().remove(place);
            drop(ended);
        }
    }

    /// Drops what the builds in progress still hold for `consumer`.
    fn release_unread(&self, consumer: ConsumerId) {
        let mut collections = self.collections.borrow_mut();
        if collections.is_empty() {
            return;
        }
        let mut unread = Vec::new();
        for open in &mut *collections {
            if open.consumer == consumer {
                open.read = 0;
                unread.append(&mut open.unread);
            }
        }
    }

    fn clear_projections(&self, consumer: ConsumerId) {
        take_entry(&self.inherited_projections, consumer);
    }

    /// Whether `consumer` observes the source at `address`.
    fn observes_source(&self, consumer: Consumer, address: usize) -> bool {
        let read = self.read_so_far(consumer.id).unwrap_or(usize::MAX);
        self.dependencies_of(consumer).is_some_and(|place| {
            let dependencies = self.dependencies.borrow();
            dependencies
                .get(place)
                .is_some_and(|group| group.sources.contains(address, read))
        }) || self
            .inherited_projections
            .borrow()
            .get(&consumer.id)
            .is_some_and(|groups| {
                groups
                    .iter()
                    .any(|(_, group)| group.sources.contains(address, usize::MAX))
            })
    }

    fn dependency_count(&self, consumer: Consumer) -> usize {
        let read = self.read_so_far(consumer.id).unwrap_or(usize::MAX);
        let direct = self.dependencies_of(consumer).map_or(0, |place| {
            let dependencies = self.dependencies.borrow();
            dependencies
                .get(place)
                .map_or(0, |group| group.sources.count(read))
        });
        direct
            + self
                .pinned_sources
                .borrow()
                .get(&consumer.id)
                .map_or(0, |group| group.sources.count(usize::MAX))
            + self
                .inherited_projections
                .borrow()
                .get(&consumer.id)
                .map_or(0, |groups| {
                    groups
                        .iter()
                        .map(|(_, group)| group.sources.count(usize::MAX))
                        .sum()
                })
    }
    fn mark_dirty(&self, consumer: ConsumerId) {
        let first = {
            let mut dirty = self.dirty.borrow_mut();
            let first = dirty.is_empty();
            dirty.insert(consumer);
            first
        };
        if first && let Some(notify) = self.on_first_dirty.get() {
            notify();
        }
    }

    fn is_dirty(&self, consumer: ConsumerId) -> bool {
        self.dirty.borrow().contains(&consumer)
    }
    fn take_dirty(&self, consumer: ConsumerId) -> bool {
        let mut dirty = self.dirty.borrow_mut();
        !dirty.is_empty() && dirty.remove(&consumer)
    }
    fn take_all_dirty(&self) -> Vec<ConsumerId> {
        self.dirty.borrow_mut().drain().collect()
    }
}

/// Takes what `table` holds for `consumer`. Every element asks each table as
/// it leaves, and most tables are empty most of the time, so an empty one is
/// not probed.
fn take_entry<T>(table: &RefCell<FastHashMap<ConsumerId, T>>, consumer: ConsumerId) -> Option<T> {
    let mut table = table.borrow_mut();
    if table.is_empty() {
        return None;
    }
    table.remove(&consumer)
}

/// One consumer or a pair of them, shared by every context for them.
#[derive(Clone, Copy)]
struct ConsumerEntry {
    first: ConsumerId,
    contexts: u32,
    /// Whether the second consumer of the pair is in use too.
    paired: bool,
    /// Where [`TrackerInner::dependencies`] has those of each.
    dependencies: [Option<ArenaId>; 2],
}

/// A consumer and where its tracker keeps it, so what it depends on is found
/// without a table.
#[derive(Clone, Copy)]
pub(crate) struct Consumer {
    id: ConsumerId,
    slot: u32,
}

/// Where a tracker keeps a consumer, and which one of its pair is meant.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ConsumerPlace {
    slot: u32,
    second: bool,
}

enum ConsumerSlot {
    Live(ConsumerEntry),
    Free { next: Option<u32> },
}

/// The consumers of one tracker. Every element has a pair, so they share a
/// list instead of an allocation each.
#[derive(Default)]
struct ConsumerSlots {
    slots: Vec<ConsumerSlot>,
    first_free: Option<u32>,
}

impl ConsumerSlots {
    /// Adds a consumer held by one context.
    fn insert(&mut self, first: ConsumerId) -> u32 {
        let entry = ConsumerSlot::Live(ConsumerEntry {
            first,
            contexts: 1,
            paired: false,
            dependencies: [None; 2],
        });
        let Some(slot) = self.first_free else {
            let slot = u32::try_from(self.slots.len()).expect("fewer than 2^32 consumers");
            self.slots.push(entry);
            return slot;
        };
        let ConsumerSlot::Free { next } = std::mem::replace(&mut self.slots[slot as usize], entry)
        else {
            unreachable!("the free list holds free places only");
        };
        self.first_free = next;
        slot
    }

    fn remove(&mut self, slot: u32) -> ConsumerEntry {
        let next = self.first_free.replace(slot);
        match std::mem::replace(&mut self.slots[slot as usize], ConsumerSlot::Free { next }) {
            ConsumerSlot::Live(entry) => entry,
            ConsumerSlot::Free { .. } => unreachable!("a consumer ends once"),
        }
    }

    /// The entry of `consumer` for where its dependencies are; `None` once
    /// its contexts are gone, even if its place has a new consumer.
    fn dependencies_mut(&mut self, consumer: Consumer) -> Option<&mut Option<ArenaId>> {
        match self.slots.get_mut(consumer.slot as usize)? {
            ConsumerSlot::Live(entry) if entry.first == consumer.id.first_of_pair() => {
                let second = consumer.id != entry.first;
                Some(&mut entry.dependencies[usize::from(second)])
            }
            _ => None,
        }
    }

    fn live(&self, slot: u32) -> &ConsumerEntry {
        match &self.slots[slot as usize] {
            ConsumerSlot::Live(entry) => entry,
            ConsumerSlot::Free { .. } => unreachable!("a context keeps its consumer"),
        }
    }

    fn live_mut(&mut self, slot: u32) -> &mut ConsumerEntry {
        match &mut self.slots[slot as usize] {
            ConsumerSlot::Live(entry) => entry,
            ConsumerSlot::Free { .. } => unreachable!("a context keeps its consumer"),
        }
    }
}

/// The values one [`Environment`] provides, by type.
///
/// Most scopes provide a single value, and a read walks every scope up to the
/// provider. Comparing a few types in place is cheaper than probing a table
/// in another allocation at each of them.
enum InheritedValues {
    Few(FewValues),
    Many(FastHashMap<TypeId, Rc<dyn Any>>),
    /// A table other scopes provide too, below a few values of this one.
    Shared(Box<(InheritedTable, FewValues)>),
}

type FewValues = smallvec::SmallVec<[(TypeId, Rc<dyn Any>); 1]>;

/// An immutable set of inherited values, by type, that any number of scopes
/// can provide without a copy each; see [`BuildContext::provide_table`].
#[doc(hidden)]
#[derive(Clone)]
pub struct InheritedTable(Rc<InheritedTableValues>);

struct InheritedTableValues {
    values: FastHashMap<TypeId, Rc<dyn Any>>,
    marks: u64,
}

impl InheritedTable {
    #[must_use]
    pub fn new(values: impl IntoIterator<Item = (TypeId, Rc<dyn Any>)>) -> Self {
        let values: FastHashMap<_, _> = values.into_iter().collect();
        let marks = values.keys().fold(0, |marks, &key| marks | type_mark(key));
        Self(Rc::new(InheritedTableValues { values, marks }))
    }
}

impl Default for InheritedValues {
    fn default() -> Self {
        Self::Few(smallvec::SmallVec::new())
    }
}

impl InheritedValues {
    const MAX_FEW: usize = 4;

    fn get(&self, type_id: TypeId) -> Option<&Rc<dyn Any>> {
        let find = |entries: &'_ FewValues| entries.iter().position(|(key, _)| *key == type_id);
        match self {
            Self::Few(entries) => find(entries).map(|index| &entries[index].1),
            Self::Many(entries) => entries.get(&type_id),
            Self::Shared(shared) => {
                let (table, own) = &**shared;
                match find(own) {
                    Some(index) => Some(&own[index].1),
                    None => table.0.values.get(&type_id),
                }
            }
        }
    }

    fn contains(&self, type_id: TypeId) -> bool {
        self.get(type_id).is_some()
    }

    /// Stores `value` and returns the one it replaces, unless that belongs
    /// to a shared table.
    fn insert(&mut self, type_id: TypeId, value: Rc<dyn Any>) -> Option<Rc<dyn Any>> {
        let few = match self {
            Self::Few(entries) => Some(entries),
            Self::Shared(shared) => Some(&mut shared.1),
            Self::Many(_) => None,
        };
        if let Some(entries) = few {
            if let Some((_, stored)) = entries.iter_mut().find(|(key, _)| *key == type_id) {
                return Some(std::mem::replace(stored, value));
            }
            if entries.len() < Self::MAX_FEW {
                entries.push((type_id, value));
                return None;
            }
        }
        self.reserve(1).insert(type_id, value)
    }

    fn remove(&mut self, type_id: TypeId) -> Option<Rc<dyn Any>> {
        if let Self::Few(entries) = self {
            let index = entries.iter().position(|(key, _)| *key == type_id)?;
            return Some(entries.swap_remove(index).1);
        }
        self.reserve(0).remove(&type_id)
    }

    /// The values as a table with room for `additional` more.
    fn reserve(&mut self, additional: usize) -> &mut FastHashMap<TypeId, Rc<dyn Any>> {
        match self {
            Self::Few(entries) => {
                let mut table = FastHashMap::with_capacity_and_hasher(
                    entries.len() + additional,
                    FastBuildHasher::default(),
                );
                table.extend(entries.drain(..));
                *self = Self::Many(table);
            }
            Self::Shared(shared) => {
                let (shared, own) = &mut **shared;
                let mut table = shared.0.values.clone();
                table.extend(own.drain(..));
                *self = Self::Many(table);
            }
            Self::Many(_) => {}
        }
        let Self::Many(table) = self else {
            unreachable!("the values became a table above");
        };
        table.reserve(additional);
        table
    }
}

/// The scope that provides an inherited value, which it does not keep alive.
#[doc(hidden)]
#[derive(Clone)]
pub struct InheritedOwner(Weak<Environment>);

impl PartialEq for InheritedOwner {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

impl fmt::Debug for InheritedOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "InheritedOwner({:p})", self.0.as_ptr())
    }
}

struct Environment {
    parent: Option<Rc<Environment>>,
    values: RefCell<InheritedValues>,
    /// The [`type_mark`] of every type stored so far. A read goes past the
    /// scopes without its mark, most of those it visits, on this word alone.
    marks: Cell<u64>,
    revision: Cell<u64>,
    /// What notifies the readers of a type this scope provides, or that was
    /// missing when a consumer read it here. A scope has few of them.
    sources: RefCell<smallvec::SmallVec<[(TypeId, DependencySource); 1]>>,
    // Drop after values so the notifier outlives this inherited scope.
    tracker: Rc<TrackerInner>,
}

impl Environment {
    fn root(tracker: Rc<TrackerInner>) -> Rc<Self> {
        Rc::new(Self {
            parent: None,
            values: RefCell::default(),
            marks: Cell::new(0),
            revision: Cell::new(0),
            sources: RefCell::default(),
            tracker,
        })
    }

    fn child(parent: &Rc<Self>) -> Rc<Self> {
        Rc::new(Self {
            parent: Some(parent.clone()),
            values: RefCell::default(),
            marks: Cell::new(0),
            revision: Cell::new(0),
            sources: RefCell::default(),
            tracker: parent.tracker.clone(),
        })
    }

    /// Runs `read` with the source of `type_id` in this scope.
    fn with_source<R>(&self, type_id: TypeId, read: impl FnOnce(&DependencySource) -> R) -> R {
        let mut sources = self.sources.borrow_mut();
        let index = sources
            .iter()
            .position(|(key, _)| *key == type_id)
            .unwrap_or_else(|| {
                let source = DependencySource::default();
                // A scope with a second type read in it is usually one that
                // provides several, such as a page's theme.
                if sources.len() == 1 {
                    sources.reserve(5);
                }
                sources.push((type_id, source));
                sources.len() - 1
            });
        read(&sources[index].1)
    }

    /// The source of `type_id` in this scope, if a consumer ever read it.
    fn source(&self, type_id: TypeId) -> Option<DependencySource> {
        let sources = self.sources.borrow();
        let entry = sources.iter().find(|(key, _)| *key == type_id);
        entry.map(|(_, source)| source.clone())
    }

    /// Tells the consumers that read `type_id` in this scope.
    fn invalidate(&self, type_id: TypeId) {
        if let Some(source) = self.source(type_id) {
            source.notify();
        }
    }

    fn lookup(self: &Rc<Self>, type_id: TypeId) -> Option<(&Rc<Self>, Rc<dyn Any>)> {
        let mark = type_mark(type_id);
        let mut environment = self;
        loop {
            if let Some(value) = environment.own(type_id, mark) {
                return Some((environment, value));
            }
            environment = environment.parent.as_ref()?;
        }
    }

    /// The value this scope itself provides; `mark` is `type_id`'s
    /// [`type_mark`].
    #[inline]
    fn own(&self, type_id: TypeId, mark: u64) -> Option<Rc<dyn Any>> {
        if self.marks.get() & mark == 0 {
            return None;
        }
        self.values.borrow().get(type_id).cloned()
    }

    /// Stores `values`, replacing those of the same types, as one revision.
    fn store(&self, values: impl ExactSizeIterator<Item = (TypeId, Rc<dyn Any>)>) {
        // Values may read the scope as they are dropped.
        let mut replaced = smallvec::SmallVec::<[Rc<dyn Any>; 1]>::new();
        {
            let mut stored = self.values.borrow_mut();
            if values.len() > InheritedValues::MAX_FEW {
                stored.reserve(values.len());
            }
            let mut marks = self.marks.get();
            for (type_id, value) in values {
                marks |= type_mark(type_id);
                replaced.extend(stored.insert(type_id, value));
            }
            self.marks.set(marks);
        }
        self.revision.set(next_revision(self.revision.get()));
    }
}

/// One of 64 bits standing for `type_id` in [`Environment::marks`].
fn type_mark(type_id: TypeId) -> u64 {
    1 << (FastBuildHasher::default().hash_one(type_id) >> 58)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConsumerId(u64);

impl ConsumerId {
    #[must_use]
    pub fn new() -> Self {
        // The odd identities are left for `BuildContext::for_paired_consumer`.
        Self(NEXT_CONSUMER.next() << 1)
    }

    /// The first consumer of the pair this one belongs to, or itself. A host
    /// that files both consumers of an element needs only this entry.
    #[doc(hidden)]
    #[must_use]
    pub const fn first_of_pair(self) -> Self {
        Self(self.0 & !1)
    }

    const fn second_of_pair(self) -> Self {
        Self(self.0 | 1)
    }

    #[must_use]
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl Default for ConsumerId {
    fn default() -> Self {
        Self::new()
    }
}

/// A read-only summary of the dependencies currently collected for a context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DependencySnapshot {
    count: usize,
    dirty: bool,
}

impl DependencySnapshot {
    #[must_use]
    pub const fn count(self) -> usize {
        self.count
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.count == 0
    }

    #[must_use]
    pub const fn is_dirty(self) -> bool {
        self.dirty
    }
}

struct ActiveScope {
    tracker: Rc<TrackerInner>,
    consumer: Consumer,
}

thread_local! {
    static ACTIVE_SCOPES: RefCell<Vec<ActiveScope>> = const { RefCell::new(Vec::new()) };
}

/// A scoped build context. Cloning a context keeps the same consumer identity;
/// [`BuildContext::for_related_consumer`] creates a distinct one.
pub struct BuildContext {
    /// Counted by the tracker, once for every context that holds it.
    consumer: ConsumerPlace,
    environment: Rc<Environment>,
}

impl Clone for BuildContext {
    fn clone(&self) -> Self {
        self.in_environment(self.environment.clone())
    }
}

impl Drop for BuildContext {
    fn drop(&mut self) {
        self.tracker().release_consumer(self.consumer);
    }
}

impl fmt::Debug for BuildContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildContext")
            .field("consumer", &self.consumer_id())
            .field("dependency_count", &self.dependency_count())
            .field("dirty", &self.is_dirty())
            .finish()
    }
}

impl Default for BuildContext {
    fn default() -> Self {
        Self::new()
    }
}

impl BuildContext {
    fn tracker(&self) -> &Rc<TrackerInner> {
        &self.environment.tracker
    }

    /// Another context for this one's consumer. `environment` must belong to
    /// the same tracker.
    fn in_environment(&self, environment: Rc<Environment>) -> Self {
        self.tracker().retain_consumer(self.consumer);
        Self {
            consumer: self.consumer,
            environment,
        }
    }

    /// Creates an empty root context with a fresh dependency consumer.
    #[must_use]
    pub fn new() -> Self {
        let tracker = Rc::new(TrackerInner::default());
        Self {
            consumer: tracker.new_consumer(),
            environment: Environment::root(tracker),
        }
    }

    /// Creates another dependency consumer that observes the same retained
    /// inherited environment and shares this context's dependency tracker.
    #[must_use]
    pub fn for_related_consumer(&self) -> Self {
        Self {
            consumer: self.tracker().new_consumer(),
            environment: self.environment.clone(),
        }
    }

    /// Like [`Self::for_related_consumer`], with an identity whose
    /// [`ConsumerId::first_of_pair`] is the consumer of `first`. A consumer
    /// is paired at most once. The subscriptions of both end with the last
    /// context for either.
    #[doc(hidden)]
    #[must_use]
    pub fn for_paired_consumer(&self, first: &Self) -> Self {
        debug_assert!(!first.consumer.second, "pairs do not nest");
        assert!(
            Rc::ptr_eq(self.tracker(), first.tracker()),
            "a pair shares its dependency tracker"
        );
        let mut paired = first.in_environment(self.environment.clone());
        paired.consumer.second = true;
        let already_paired = {
            let mut consumers = self.tracker().consumers.borrow_mut();
            let entry = consumers.live_mut(first.consumer.slot);
            std::mem::replace(&mut entry.paired, true)
        };
        debug_assert!(!already_paired, "a consumer is paired at most once");
        paired
    }

    /// Keeps this context's consumer and its subscriptions, but looks up
    /// inherited values where `place` does. Both contexts must come from the
    /// same root.
    ///
    /// # Panics
    ///
    /// Panics if the contexts come from different roots.
    #[must_use]
    pub fn moved_to(&self, place: &Self) -> Self {
        assert!(
            Rc::ptr_eq(self.tracker(), place.tracker()),
            "a consumer stays with its dependency tracker"
        );
        self.in_environment(place.environment.clone())
    }

    /// Whether both consumers resolve inherited values from the same scope.
    #[doc(hidden)]
    #[must_use]
    pub fn shares_environment_with(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.environment, &other.environment)
    }

    /// Creates an explicit inherited lookup boundary for another consumer.
    /// Values above this point are not visible, while dependency invalidation
    /// remains in the same retained-tree tracker.
    #[must_use]
    pub fn boundary_for_consumer(&self) -> Self {
        Self {
            consumer: self.tracker().new_consumer(),
            environment: Environment::root(self.tracker().clone()),
        }
    }

    /// Returns the identity used for dependency invalidation.
    #[must_use]
    pub fn consumer_id(&self) -> ConsumerId {
        self.consumer().id
    }

    fn consumer(&self) -> Consumer {
        self.tracker().consumer(self.consumer)
    }

    /// Creates a child environment. Values in the child shadow values in its
    /// parent while keeping the same dependency tracker and consumer.
    #[must_use]
    pub fn child(&self) -> Self {
        self.in_environment(Environment::child(&self.environment))
    }

    /// Creates a child context with one inherited value.
    #[must_use]
    pub fn provide<T: Any>(&self, value: T) -> Self {
        let child = self.child();
        child.insert(value);
        child
    }

    /// Creates a child environment from a type-erased framework value. This is
    /// the retained-tree integration point; application-facing APIs should use
    /// typed `provide`/lookup methods instead.
    #[doc(hidden)]
    #[must_use]
    pub fn provide_erased(&self, type_id: TypeId, value: Rc<dyn Any>) -> Self {
        let child = self.child();
        child.environment.store(std::iter::once((type_id, value)));
        child
    }

    /// Replaces a local type-erased value and invalidates only consumers that
    /// subscribed to this exact retained environment/type key.
    #[doc(hidden)]
    pub fn set_erased(&self, type_id: TypeId, value: Rc<dyn Any>) {
        self.replace_erased(type_id, value, true);
    }

    /// Provides the values of `table` in a scope that no consumer has read
    /// yet, so none is told. The scope keeps the values it has of its own.
    #[doc(hidden)]
    pub fn provide_table(&self, table: &InheritedTable) {
        let environment = &self.environment;
        let mut stored = environment.values.borrow_mut();
        let InheritedValues::Few(own) = &mut *stored else {
            unreachable!("a table joins the first few values of a new scope");
        };
        let own = std::mem::take(own);
        *stored = InheritedValues::Shared(Box::new((table.clone(), own)));
        environment
            .marks
            .set(environment.marks.get() | table.0.marks);
        environment
            .revision
            .set(next_revision(environment.revision.get()));
    }

    /// Replaces a provider's stored value and optionally invalidates its
    /// existing consumers. Future reads always see the replacement.
    #[doc(hidden)]
    pub fn replace_erased(&self, type_id: TypeId, value: Rc<dyn Any>, notify: bool) {
        self.environment.store(std::iter::once((type_id, value)));
        if notify {
            self.environment.invalidate(type_id);
        }
    }

    /// Inserts or replaces a value in this environment. Existing consumers
    /// that watched this type are marked dirty when the value changes.
    pub fn insert<T: Any>(&self, value: T) -> bool {
        let type_id = TypeId::of::<T>();
        self.environment
            .store(std::iter::once((type_id, Rc::new(value) as Rc<dyn Any>)));
        self.environment.invalidate(type_id);
        true
    }

    /// Replaces a value only when its `PartialEq` value changed.
    pub fn set<T: Any + PartialEq>(&self, value: T) -> bool {
        let type_id = TypeId::of::<T>();
        let changed = self
            .environment
            .values
            .borrow()
            .get(type_id)
            .and_then(|old| old.downcast_ref::<T>())
            .is_none_or(|old| old != &value);
        if changed {
            self.insert(value);
        }
        changed
    }

    /// Removes a value from this environment.
    pub fn remove<T: Any>(&self) -> bool {
        let type_id = TypeId::of::<T>();
        let removed = self
            .environment
            .values
            .borrow_mut()
            .remove(type_id)
            .is_some();
        if removed {
            self.environment
                .revision
                .set(next_revision(self.environment.revision.get()));
            self.environment.invalidate(type_id);
        }
        removed
    }

    #[must_use]
    pub fn contains<T: Any>(&self) -> bool {
        self.lookup_value(TypeId::of::<T>()).is_some()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.environment.revision.get()
    }

    fn lookup_value(&self, type_id: TypeId) -> Option<(&Rc<Environment>, Rc<dyn Any>)> {
        self.environment.lookup(type_id)
    }

    /// Reads an inherited value without recording a dependency.
    #[must_use]
    pub fn read<T: Any + Clone>(&self) -> Option<T> {
        self.read_shared::<T>().map(|value| (*value).clone())
    }

    /// Alias for [`BuildContext::read`].
    #[must_use]
    pub fn get<T: Any + Clone>(&self) -> Option<T> {
        self.read()
    }

    /// Reads an inherited value as shared ownership without recording a
    /// dependency.
    #[must_use]
    pub fn read_shared<T: Any>(&self) -> Option<Rc<T>> {
        self.lookup_value(TypeId::of::<T>())
            .and_then(|(_, value)| value.downcast::<T>().ok())
    }

    #[doc(hidden)]
    pub fn inherited_provider<T: Any>(&self) -> Option<(InheritedOwner, Rc<T>)> {
        let (owner, value) = self.lookup_value(TypeId::of::<T>())?;
        Some((InheritedOwner(Rc::downgrade(owner)), value.downcast().ok()?))
    }

    #[doc(hidden)]
    pub fn inherited_provider_before<T: Any, Stop: Any>(&self) -> Option<(InheritedOwner, Rc<T>)> {
        let (owner, value) = self.bounded_inherited_provider::<T, Stop>(false)?;
        Some((InheritedOwner(Rc::downgrade(owner)), value))
    }

    #[doc(hidden)]
    pub fn root_inherited_provider_before<T: Any, Stop: Any>(
        &self,
    ) -> Option<(InheritedOwner, Rc<T>)> {
        let (owner, value) = self.bounded_inherited_provider::<T, Stop>(true)?;
        Some((InheritedOwner(Rc::downgrade(owner)), value))
    }

    fn bounded_inherited_provider<T: Any, Stop: Any>(
        &self,
        root: bool,
    ) -> Option<(&Rc<Environment>, Rc<T>)> {
        let stop = TypeId::of::<Stop>();
        let target = TypeId::of::<T>();
        let mut current = Some(&self.environment);
        let mut result = None;
        while let Some(environment) = current {
            let values = environment.values.borrow();
            if values.contains(stop) {
                break;
            }
            if let Some(value) = values.get(target)
                && let Ok(value) = value.clone().downcast::<T>()
            {
                result = Some((environment, value));
                if !root {
                    break;
                }
            }
            current = environment.parent.as_ref();
        }
        result
    }

    #[doc(hidden)]
    pub fn depend_before<T: Any, Stop: Any>(&self) -> Option<Rc<T>> {
        // Like Flutter, a bounded dependent observes the scope marker
        // even when the actual value is missing or lies above it.
        self.record_environment(TypeId::of::<Stop>());
        let (environment, value) = self.bounded_inherited_provider::<T, Stop>(false)?;
        self.record_environment_at(environment, TypeId::of::<T>());
        Some(value)
    }

    fn record_environment(&self, type_id: TypeId) {
        let environment = self
            .lookup_value(type_id)
            .map_or(&self.environment, |(environment, _)| environment);
        self.record_environment_at(environment, type_id);
    }

    fn record_environment_at(&self, environment: &Environment, type_id: TypeId) {
        environment.with_source(type_id, |source| {
            with_active_scope(|scope| scope.tracker.record_source(scope.consumer, source))
                .unwrap_or_else(|| self.tracker().record_source(self.consumer(), source));
        });
    }

    /// Tests a subscription to one exact, typed environment provider without
    /// creating a source or a registration.
    #[doc(hidden)]
    #[must_use]
    pub fn observes_inherited_provider<T: Any>(&self, owner: &InheritedOwner) -> bool {
        let Some(source) = owner
            .0
            .upgrade()
            .and_then(|environment| environment.source(TypeId::of::<T>()))
        else {
            return false;
        };
        let address = source.address();
        with_active_scope(|scope| scope.tracker.observes_source(scope.consumer, address))
            .unwrap_or_else(|| self.tracker().observes_source(self.consumer(), address))
    }

    /// Inspects one retained consumer's subscription to a provider's local
    /// environment, without reading the value or introducing dependencies.
    #[doc(hidden)]
    #[must_use]
    pub fn observes_local_provider(&self, provider: &Self, type_id: TypeId) -> bool {
        Rc::ptr_eq(self.tracker(), provider.tracker())
            && provider.environment.source(type_id).is_some_and(|source| {
                self.tracker()
                    .observes_source(self.consumer(), source.address())
            })
    }

    /// Reads a value and records the environment lookup as a dependency.
    #[must_use]
    pub fn depend<T: Any + Clone>(&self) -> Option<T> {
        self.depend_shared::<T>().map(|value| (*value).clone())
    }

    /// Reads a shared inherited value while recording the dependency without
    /// cloning the value itself.
    #[must_use]
    pub fn depend_shared<T: Any>(&self) -> Option<Rc<T>> {
        let type_id = TypeId::of::<T>();
        let Some((environment, value)) = self.lookup_value(type_id) else {
            self.record_environment_at(&self.environment, type_id);
            return None;
        };
        self.record_environment_at(environment, type_id);
        value.downcast().ok()
    }

    /// Visits matching ancestor providers from nearest to farthest and
    /// observes only the one that supplies a projected value.
    #[doc(hidden)]
    #[must_use]
    pub fn depend_mapped<T: Any, R>(&self, mut project: impl FnMut(&T) -> Option<R>) -> Option<R> {
        let mut result = None;
        self.visit_inherited::<T>(|value, track| {
            let Some(value) = project(value) else {
                return true;
            };
            track();
            result = Some(value);
            false
        });
        result
    }

    /// Visits inherited providers nearest first. The callback can subscribe
    /// to each exact provider independently and return false to stop.
    #[doc(hidden)]
    pub fn visit_inherited<T: Any>(&self, mut visit: impl FnMut(&T, &dyn Fn()) -> bool) {
        let type_id = TypeId::of::<T>();
        let mark = type_mark(type_id);
        let mut current = Some(self.environment.as_ref());
        while let Some(environment) = current {
            let value = environment.own(type_id, mark);
            if let Some(value) = value.and_then(|value| value.downcast::<T>().ok()) {
                let track = || self.record_environment_at(environment, type_id);
                if !visit(&value, &track) {
                    return;
                }
            }
            current = environment.parent.as_deref();
        }
    }

    /// Identifies the consumer receiving inherited dependencies.
    #[doc(hidden)]
    #[must_use]
    pub fn inherited_dependency_consumer(&self) -> ConsumerId {
        with_active_scope(|scope| scope.consumer.id).unwrap_or_else(|| self.consumer_id())
    }

    /// Observes a provider-owned dependency until this consumer leaves its
    /// inherited scope, not just until its next build.
    #[doc(hidden)]
    pub fn retain_inherited_source(&self, source: &DependencySource) {
        with_active_scope(|scope| {
            scope.tracker.pin_source(scope.consumer.id, source);
        })
        .unwrap_or_else(|| self.tracker().pin_source(self.consumer_id(), source));
    }

    /// Observes inherited values from nearest to farthest until the predicate
    /// rejects one. The rejected provider is observed too. Unlike ordinary
    /// build dependencies, the visited providers stay observed across
    /// rebuilds until this context is cleared or rebound.
    #[doc(hidden)]
    #[must_use]
    pub fn all_retained_inherited<T: Any>(&self, mut accept: impl FnMut(&T) -> bool) -> bool {
        let type_id = TypeId::of::<T>();
        let mark = type_mark(type_id);
        let mut current = Some(self.environment.as_ref());
        let mut outermost = self.environment.as_ref();
        let mut observed_provider = false;
        let observe = |environment: &Environment| {
            environment.with_source(type_id, |source| {
                with_active_scope(|scope| scope.tracker.retain_inherited(scope.consumer, source))
                    .unwrap_or_else(|| self.tracker().retain_inherited(self.consumer(), source));
            });
        };
        while let Some(environment) = current {
            outermost = environment;
            let value = environment.own(type_id, mark);
            if let Some(value) = value.and_then(|value| value.downcast::<T>().ok()) {
                observed_provider = true;
                observe(environment);
                if !accept(&value) {
                    return false;
                }
            }
            current = environment.parent.as_deref();
        }
        if !observed_provider {
            // Reading the default is still an inherited dependency. A keyed
            // consumer can move below a provider with the same initial value
            // and must rebuild to subscribe to subsequent changes there.
            observe(outermost);
        }
        true
    }

    /// Observes the conjunction of all flags of this inherited type. Only a
    /// change of the combined value invalidates the consumer; changing a
    /// gate hidden by another false gate does not rebuild it.
    #[doc(hidden)]
    #[must_use]
    pub fn all_inherited_filtered<T: Any, P: Fn(&T) -> bool + Copy + 'static>(
        &self,
        enabled: P,
    ) -> bool {
        let type_id = TypeId::of::<T>();
        let mut providers = smallvec::SmallVec::<[DependencySource; 2]>::new();
        let mut current = Some(self.environment.as_ref());
        let mut initial = true;
        while let Some(environment) = current {
            if let Some(value) = environment
                .values
                .borrow()
                .get(type_id)
                .and_then(|value| value.downcast_ref::<T>())
            {
                providers.push(environment.with_source(type_id, Clone::clone));
                initial &= enabled(value);
            }
            current = environment.parent.as_deref();
        }

        let project = move |origin: &Environment| {
            let mut current = Some(origin);
            while let Some(environment) = current {
                let values = environment.values.borrow();
                if values
                    .get(type_id)
                    .and_then(|value| value.downcast_ref::<T>())
                    .is_some_and(|value| !enabled(value))
                {
                    return false;
                }
                current = environment.parent.as_deref();
            }
            true
        };
        let observe = |tracker: &Rc<TrackerInner>, consumer| {
            tracker.record_projection(
                consumer,
                TypeId::of::<(T, P)>(),
                &providers,
                &self.environment,
                initial,
                project,
            )
        };
        with_active_scope(|scope| observe(&scope.tracker, scope.consumer.id))
            .unwrap_or_else(|| observe(self.tracker(), self.consumer_id()));
        initial
    }

    /// Alias for [`BuildContext::depend`], matching reactive UI terminology.
    #[must_use]
    pub fn watch<T: Any + Clone>(&self) -> Option<T> {
        self.depend()
    }

    /// Enters this context as the active build scope. Signal reads made while
    /// the guard is alive are associated with this context's consumer.
    #[must_use]
    pub fn enter(&self) -> ContextGuard {
        let mut guard = self.enter_as(self.consumer());
        guard.context = Some(self.clone());
        guard
    }

    /// Enters the scope of `consumer`, this context's own, without holding
    /// it: the caller keeps the context for as long as the guard.
    fn enter_as(&self, consumer: Consumer) -> ContextGuard {
        ACTIVE_SCOPES.with(|scopes| {
            scopes.borrow_mut().push(ActiveScope {
                tracker: self.tracker().clone(),
                consumer,
            });
        });
        ContextGuard {
            context: None,
            _read_only: crate::reactivity::ReadOnlyGuard::enter(),
            _tracking: TrackingGuard::enter_context(self.tracker().clone(), consumer),
        }
    }

    /// Alias for [`BuildContext::enter`].
    #[must_use]
    pub fn scope(&self) -> ContextGuard {
        self.enter()
    }

    /// Clears old dependencies, enters the build scope, and invokes the
    /// callback. This is the normal runtime integration point.
    pub fn build<R>(&self, callback: impl FnOnce(&BuildContext) -> R) -> R {
        let consumer = self.consumer();
        let _collection = self.tracker().recollect(consumer);
        let _guard = self.enter_as(consumer);
        callback(self)
    }

    /// Runs a closure in a fresh dependency collection. Use [`BuildContext::build`]
    /// when the callback needs the context as an argument.
    pub fn run<R>(&self, callback: impl FnOnce() -> R) -> R {
        let consumer = self.consumer();
        let _collection = self.tracker().recollect(consumer);
        let _guard = self.enter_as(consumer);
        callback()
    }

    /// Alias for [`BuildContext::build`].
    pub fn with_context<R>(&self, callback: impl FnOnce(&BuildContext) -> R) -> R {
        self.build(callback)
    }

    pub fn clear_dependencies(&self) {
        let consumer = self.consumer();
        let dependencies = self.tracker().take_dependencies_of(consumer);
        self.tracker().clear(consumer.id, dependencies);
    }

    /// Ends the dependencies of a pair of consumers whose owner is going
    /// away, even if a clone of one of these contexts outlives it. The last
    /// context for a pair ends them by itself when dropped.
    #[doc(hidden)]
    pub fn retire_pair(first: Self, second: Self) {
        debug_assert_eq!(first.consumer.slot, second.consumer.slot);
        let ended = {
            let mut consumers = first.tracker().consumers.borrow_mut();
            let entry = consumers.live_mut(first.consumer.slot);
            (entry.contexts > 2).then(|| {
                let ended = *entry;
                entry.dependencies = [None; 2];
                ended
            })
        };
        if let Some(entry) = ended {
            first.tracker().clear_pair(entry);
        }
    }

    #[must_use]
    pub fn dependency_count(&self) -> usize {
        self.tracker().dependency_count(self.consumer())
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.tracker().is_dirty(self.consumer_id())
    }

    /// Takes and clears this consumer's invalidation bit.
    pub fn take_dirty(&self) -> bool {
        self.tracker().take_dirty(self.consumer_id())
    }

    /// Registers the retained host's optional notification before mounting
    /// consumers. Notifies on an empty-to-dirty transition, without draining
    /// the pending identities or holding the dirty queue across the callback.
    #[doc(hidden)]
    pub fn install_dirty_notifier(&self, notify: impl Fn() + 'static) {
        assert!(
            self.tracker().on_first_dirty.set(Box::new(notify)).is_ok(),
            "a retained tracker can only be installed in one host",
        );
    }

    /// Installs what [`active_build`] hands to code running in a build of this
    /// retained root, replacing an earlier host. The root keeps it alive.
    #[doc(hidden)]
    pub fn install_host(&self, host: Rc<dyn Any>) {
        let previous = self.tracker().host.replace(Some(host));
        drop(previous);
    }

    /// Drains all dirty consumers that share this retained dependency tracker.
    /// Schedulers use this to translate precise inherited-value invalidations
    /// into their own element work queues.
    #[doc(hidden)]
    pub fn take_dirty_consumers(&self) -> Vec<ConsumerId> {
        self.tracker().take_all_dirty()
    }

    /// Drains only dirty consumers selected by the current build scope.
    /// The selector must not access this tracker while the drain is active.
    #[doc(hidden)]
    pub fn take_dirty_consumers_where(
        &self,
        mut keep: impl FnMut(ConsumerId) -> bool,
    ) -> Vec<ConsumerId> {
        self.tracker()
            .dirty
            .borrow_mut()
            .extract_if(|consumer| keep(*consumer))
            .collect()
    }

    /// Whether this retained dependency tracker currently has invalidated
    /// consumers. Framework schedulers use this to request a frame without
    /// consuming the identities that reconciliation still needs to drain.
    #[doc(hidden)]
    #[must_use]
    pub fn has_dirty_consumers(&self) -> bool {
        !self.tracker().dirty.borrow().is_empty()
    }

    /// Whether `consumer` was invalidated and waits for its next build, for
    /// any consumer that shares this retained dependency tracker.
    #[doc(hidden)]
    #[must_use]
    pub fn is_consumer_dirty(&self, consumer: ConsumerId) -> bool {
        self.tracker().is_dirty(consumer)
    }

    #[must_use]
    pub fn dependencies(&self) -> DependencySnapshot {
        DependencySnapshot {
            count: self.dependency_count(),
            dirty: self.is_dirty(),
        }
    }
}

/// Restores the previous active build scope when dropped.
pub struct ContextGuard {
    _tracking: TrackingGuard,
    _read_only: crate::reactivity::ReadOnlyGuard,
    /// Keeps the consumer of a scope that may outlive its context. Its last
    /// context may end subscriptions, so it is dropped last, once the scopes
    /// are no longer borrowed.
    context: Option<BuildContext>,
}

impl Drop for ContextGuard {
    fn drop(&mut self) {
        ACTIVE_SCOPES.with(|scopes| {
            let _ = scopes.borrow_mut().pop();
        });
    }
}

/// The build running on this thread: the consumer that collects its reads and
/// the host of its retained root, if one was installed.
#[doc(hidden)]
#[must_use]
pub fn active_build() -> Option<(ConsumerId, Option<Rc<dyn Any>>)> {
    // Reactive values can be dropped while the thread's storage is.
    ACTIVE_SCOPES
        .try_with(|scopes| {
            let scopes = scopes.borrow();
            let scope = scopes.last()?;
            Some((scope.consumer.id, scope.tracker.host.borrow().clone()))
        })
        .ok()
        .flatten()
}

/// Whether the build running on this thread has read `source` so far, not only
/// the build before it.
#[doc(hidden)]
#[must_use]
pub fn active_build_reads(source: &DependencySource) -> bool {
    with_active_scope(|scope| {
        let address = source.address();
        scope.tracker.observes_source(scope.consumer, address)
    })
    .unwrap_or(false)
}

fn with_active_scope<R>(callback: impl FnOnce(&ActiveScope) -> R) -> Option<R> {
    ACTIVE_SCOPES.with(|scopes| scopes.borrow().last().map(callback))
}

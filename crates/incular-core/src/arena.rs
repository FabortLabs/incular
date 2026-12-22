//! Safe generational storage used by retained framework trees.

use std::fmt;

/// Stable slot identity. A removed slot increments its generation before reuse.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ArenaId {
    index: u32,
    generation: u32,
}

impl ArenaId {
    #[must_use]
    pub const fn from_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }

    /// Slot generation, bumped on removal so reused slots are distinguishable.
    #[must_use]
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

impl fmt::Debug for ArenaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArenaId({}, {})", self.index, self.generation)
    }
}

const PAGE_SLOTS: usize = 256;

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

// Keep generations inline with live values on the lookup path. An empty
// page can shed its payload without renumbering any slot or changing the
// free list (including slots permanently retired at u32::MAX).
struct Page<T> {
    slots: Vec<Slot<T>>,
    live: usize,
    generations: Option<Box<[u32]>>,
}

impl<T> Page<T> {
    fn park(&mut self) {
        debug_assert_eq!(self.live, 0);
        self.generations = Some(self.slots.iter().map(|s| s.generation).collect());
        self.slots = Vec::new();
    }

    fn activate(&mut self) {
        if let Some(generations) = self.generations.take() {
            self.slots = Vec::with_capacity(PAGE_SLOTS);
            self.slots
                .extend(generations.iter().map(|&generation| Slot {
                    generation,
                    value: None,
                }));
        }
        self.live += 1;
    }
}

/// Compact safe arena used by persistent framework trees. It never exposes
/// references across mutations, so tree algorithms can remain ordinary
/// `&mut self` code.
pub struct Arena<T> {
    pages: Vec<Page<T>>,
    warm_empty: Option<usize>,
    slot_count: usize,
    free: Vec<u32>,
    len: usize,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Arena<T> {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pages: Vec::new(),
            warm_empty: None,
            slot_count: 0,
            free: Vec::new(),
            len: 0,
        }
    }

    pub fn insert(&mut self, value: T) -> ArenaId {
        if let Some(index) = self.free.pop() {
            let page = &mut self.pages[index as usize / PAGE_SLOTS];
            page.activate();
            let slot = &mut page.slots[index as usize % PAGE_SLOTS];
            debug_assert!(slot.value.is_none());
            slot.value = Some(value);
            self.len += 1;
            ArenaId::from_parts(index, slot.generation)
        } else {
            let index = u32::try_from(self.slot_count).expect("arena identity space exhausted");
            if self.slot_count.is_multiple_of(PAGE_SLOTS) {
                // Small arenas grow on demand. Once a page is full it never
                // moves again, even if the directory of pages reallocates.
                let capacity = if self.pages.is_empty() { 8 } else { PAGE_SLOTS };
                self.pages.push(Page {
                    slots: Vec::with_capacity(capacity),
                    live: 0,
                    generations: None,
                });
            }
            let page = self.pages.last_mut().expect("allocated an arena page");
            // Even an all-retired partial tail can be parked.
            page.activate();
            page.slots.push(Slot {
                generation: 0,
                value: Some(value),
            });
            self.slot_count += 1;
            self.len += 1;
            ArenaId::from_parts(index, 0)
        }
    }

    #[must_use]
    pub fn get(&self, id: ArenaId) -> Option<&T> {
        let slot = self
            .pages
            .get(id.index as usize / PAGE_SLOTS)?
            .slots
            .get(id.index as usize % PAGE_SLOTS)?;
        (slot.generation == id.generation)
            .then_some(slot.value.as_ref())
            .flatten()
    }

    pub fn get_mut(&mut self, id: ArenaId) -> Option<&mut T> {
        let slot = self
            .pages
            .get_mut(id.index as usize / PAGE_SLOTS)?
            .slots
            .get_mut(id.index as usize % PAGE_SLOTS)?;
        (slot.generation == id.generation)
            .then_some(slot.value.as_mut())
            .flatten()
    }

    pub fn remove(&mut self, id: ArenaId) -> Option<T> {
        let index = id.index as usize / PAGE_SLOTS;
        let page = self.pages.get_mut(index)?;
        let slot = page.slots.get_mut(id.index as usize % PAGE_SLOTS)?;
        if slot.generation != id.generation {
            return None;
        }
        let value = slot.value.take()?;
        if let Some(next_generation) = slot.generation.checked_add(1) {
            slot.generation = next_generation;
            self.free.push(id.index);
        }
        self.len -= 1;
        page.live -= 1;
        // The last emptied page is also first in line for LIFO reuse.
        // It may have been reactivated since; check before parking it.
        if page.live == 0
            && let Some(previous) = self.warm_empty.replace(index)
            && previous != index
            && self.pages[previous].live == 0
        {
            self.pages[previous].park();
        }
        Some(value)
    }

    #[must_use]
    pub fn contains(&self, id: ArenaId) -> bool {
        self.get(id).is_some()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Slots ever used, free ones included: every id's index is below it.
    #[must_use]
    pub const fn slot_count(&self) -> usize {
        self.slot_count
    }

    pub fn iter(&self) -> impl Iterator<Item = (ArenaId, &T)> {
        self.iter_slots(0..self.slot_count)
    }

    /// Visits live slots in an index range, preserving their generations.
    pub fn iter_slots(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = (ArenaId, &T)> {
        let start = range.start.min(self.slot_count);
        let end = range.end.clamp(start, self.slot_count);
        self.pages[start / PAGE_SLOTS..end.div_ceil(PAGE_SLOTS)]
            .iter()
            .enumerate()
            .flat_map(move |(page, entry)| {
                let slots = &entry.slots;
                let base = (start / PAGE_SLOTS + page) * PAGE_SLOTS;
                let first = start.saturating_sub(base).min(slots.len());
                let last = (end - base).min(slots.len());
                slots[first..last]
                    .iter()
                    .enumerate()
                    .map(move |(i, slot)| (base + first + i, slot))
            })
            .filter_map(|(index, slot)| {
                slot.value.as_ref().map(|value| {
                    (
                        ArenaId::from_parts(
                            u32::try_from(index).expect("arena index was validated on insertion"),
                            slot.generation,
                        ),
                        value,
                    )
                })
            })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (ArenaId, &mut T)> {
        self.pages
            .iter_mut()
            .enumerate()
            .flat_map(|(page, entry)| {
                entry
                    .slots
                    .iter_mut()
                    .enumerate()
                    .map(move |(offset, slot)| (page * PAGE_SLOTS + offset, slot))
            })
            .filter_map(|(index, slot)| {
                let generation = slot.generation;
                slot.value.as_mut().map(|value| {
                    (
                        ArenaId::from_parts(
                            u32::try_from(index).expect("arena index was validated on insertion"),
                            generation,
                        ),
                        value,
                    )
                })
            })
    }
}

//! Stable sorts that add little machine code per element type.
//!
//! The standard library compiles its sorts once for each element type and
//! comparison: 4 to 12 KB each, which came to 3% of a web build over the
//! framework's call sites. Most of those lists hold a few focus nodes,
//! semantic siblings or gradient stops. [`CompactSort`] sorts such short
//! lists by insertion, as the standard library does, and sorts the positions
//! of a longer list with one routine that every type shares, which costs a
//! call through a pointer per comparison. A shuffled list of 20 to 100
//! elements takes up to 1.7 times as long as with the standard sort; short,
//! long and already sorted lists take about the same.
//!
//! Keep the standard sorts for lists that are long and sorted every frame,
//! and for integers, whose sorts are shared anyway.

use std::cmp::Ordering;

/// Lists up to this length are sorted in place by insertion.
const INSERTION_LENGTH: usize = 20;

/// Sorts for slices of framework values; see the [module docs](self).
pub trait CompactSort<T> {
    /// Sorts with `compare`, keeping the order of equal elements, like
    /// [`slice::sort_by`]. Allocates only for more than 20 elements that are
    /// out of order.
    fn compact_sort_by(&mut self, compare: impl FnMut(&T, &T) -> Ordering);

    /// Sorts by `key`, keeping the order of elements with equal keys, like
    /// [`slice::sort_by_key`].
    fn compact_sort_by_key<K: Ord>(&mut self, key: impl FnMut(&T) -> K);
}

impl<T> CompactSort<T> for [T] {
    fn compact_sort_by(&mut self, mut compare: impl FnMut(&T, &T) -> Ordering) {
        if self.len() <= INSERTION_LENGTH {
            for sorted in 1..self.len() {
                let mut index = sorted;
                while index > 0 && compare(&self[index], &self[index - 1]).is_lt() {
                    self.swap(index, index - 1);
                    index -= 1;
                }
            }
            return;
        }
        let Some(mut order) = sorted_positions(self.len(), &mut |left, right| {
            compare(&self[left], &self[right])
        }) else {
            return;
        };
        // Move each cycle of the permutation, marking its positions done.
        for start in 0..self.len() {
            let mut hole = start;
            loop {
                let source = std::mem::replace(&mut order[hole], hole);
                if source == start || source == hole {
                    break;
                }
                self.swap(hole, source);
                hole = source;
            }
        }
    }

    fn compact_sort_by_key<K: Ord>(&mut self, mut key: impl FnMut(&T) -> K) {
        self.compact_sort_by(|left, right| key(left).cmp(&key(right)));
    }
}

/// Where the elements of a list of `len` belong: the element that goes to
/// place `i` is at `positions[i]`. `None` if they are in order already.
fn sorted_positions(
    len: usize,
    compare: &mut dyn FnMut(usize, usize) -> Ordering,
) -> Option<Vec<usize>> {
    if (1..len).all(|index| compare(index - 1, index).is_le()) {
        return None;
    }
    let mut positions: Vec<usize> = (0..len).collect();
    positions.sort_by(|&left, &right| compare(left, right));
    Some(positions)
}

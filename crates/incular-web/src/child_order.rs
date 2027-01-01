//! Which children of an element have to move for a new order.

use std::collections::HashMap;

/// The children of `next` to insert, each with the child to insert it before,
/// or `None` for the end. Done in turn, they make `next` of `current`, whose
/// children that are not in `next` may stay where they are. The fewest
/// children move, as one that leaves the document even for a moment loses
/// the page focus.
pub(crate) fn insertions(current: &[u64], next: &[u64]) -> Vec<(u64, Option<u64>)> {
    let prefix = std::iter::zip(current, next)
        .take_while(|(a, b)| a == b)
        .count();
    let (current, next) = (&current[prefix..], &next[prefix..]);
    let suffix = std::iter::zip(current.iter().rev(), next.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let after = next[next.len() - suffix..].first().copied();
    let current = &current[..current.len() - suffix];
    let next = &next[..next.len() - suffix];

    let staying = longest_kept(current, next);
    let mut before = after;
    let mut insertions = Vec::with_capacity(next.len() - staying.len());
    let mut staying = staying.into_iter().rev().peekable();
    for (index, &child) in next.iter().enumerate().rev() {
        if staying.next_if_eq(&index).is_none() {
            insertions.push((child, before));
        }
        before = Some(child);
    }
    insertions
}

/// The places in `next` of the most children that are in the same order in
/// `current`, which is a longest increasing subsequence.
fn longest_kept(current: &[u64], next: &[u64]) -> Vec<usize> {
    if current.is_empty() || next.is_empty() {
        return Vec::new();
    }
    let places: HashMap<u64, usize> = current
        .iter()
        .enumerate()
        .map(|(place, &child)| (child, place))
        .collect();
    // For each length, the run of that length that ends at the lowest place.
    let mut ends: Vec<(usize, usize)> = Vec::new();
    let mut previous = vec![None; next.len()];
    for (index, child) in next.iter().enumerate() {
        let Some(&place) = places.get(child) else {
            continue;
        };
        let length = ends.partition_point(|&(end, _)| end < place);
        previous[index] = length.checked_sub(1).map(|last| ends[last].1);
        if length == ends.len() {
            ends.push((place, index));
        } else {
            ends[length] = (place, index);
        }
    }
    let last = ends.last().map(|&(_, index)| index);
    let mut kept: Vec<_> = std::iter::successors(last, |&index| previous[index]).collect();
    kept.reverse();
    kept
}

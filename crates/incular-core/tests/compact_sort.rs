//! `CompactSort` orders lists exactly like the standard stable sorts.

use incular_core::compact_sort::CompactSort;

/// A repeatable list of `len` values below `limit`, each with its position.
fn values(len: usize, limit: u32, seed: u32) -> Vec<(u32, usize)> {
    let mut state = seed;
    (0..len)
        .map(|position| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 8) % limit, position)
        })
        .collect()
}

#[test]
fn lists_of_every_length_sort_like_the_standard_stable_sort() {
    for len in (0..=64).chain([100, 1000]) {
        for (seed, limit) in [(1, 3), (2, 50), (3, u32::MAX)] {
            let source = values(len, limit, seed);
            let mut expected = source.clone();
            expected.sort_by_key(|value| value.0);

            let mut by_key = source.clone();
            by_key.compact_sort_by_key(|value| value.0);
            assert_eq!(by_key, expected, "{len} values below {limit}");

            expected.reverse();
            expected.sort_by_key(|value| std::cmp::Reverse(value.0));
            let mut by = source;
            by.reverse();
            by.compact_sort_by(|left, right| right.0.cmp(&left.0));
            assert_eq!(by, expected, "{len} values below {limit}, descending");
        }
    }
}

#[test]
fn elements_that_are_not_copied_keep_their_identity() {
    let mut names: Vec<String> = (0..40).rev().map(|index| format!("{index:02}")).collect();
    names.compact_sort_by(|left, right| left.cmp(right));
    let expected: Vec<String> = (0..40).map(|index| format!("{index:02}")).collect();
    assert_eq!(names, expected);
}

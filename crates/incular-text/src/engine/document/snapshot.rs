//! The last few versions of a paragraph editor share unchanged UTF-8 leaves.
//! The controller and input-method boundary still expose contiguous strings.
//! We compare exact bytes, not revision guesses or hashes: layout callers can
//! pass arbitrary strings, including preedit text and different documents.
use super::super::{common_prefix_len, common_suffix_len};
use smallvec::SmallVec;
use std::sync::Arc;

const LEAF: usize = 4096;

#[derive(Clone)]
struct Leaf {
    text: Arc<str>,
    breaks: usize,
}

#[derive(Default)]
pub(super) struct Snapshot {
    leaves: SmallVec<[Leaf; 1]>,
    pub(super) len: usize,
}

/// Byte counts, not necessarily character boundaries. Repeated text can
/// make the two matches overlap, so a splice must not use them twice.
#[derive(Clone, Copy, Default)]
pub(super) struct Edges {
    pub(super) prefix: usize,
    pub(super) suffix: usize,
}

impl Snapshot {
    pub(super) fn edges(&self, text: &str) -> Edges {
        let mut matched = Edges::default();
        for leaf in &self.leaves {
            let rest = &text[matched.prefix..];
            if rest.starts_with(&*leaf.text) {
                matched.prefix += leaf.text.len();
                continue;
            }
            let shared = common_prefix_len(&leaf.text, rest);
            matched.prefix += shared;
            break;
        }
        if matched.prefix == text.len() && self.len == text.len() {
            matched.suffix = text.len();
            return matched;
        }
        for leaf in self.leaves.iter().rev() {
            let rest = &text[..text.len() - matched.suffix];
            if rest.ends_with(&*leaf.text) {
                matched.suffix += leaf.text.len();
                continue;
            }
            let shared = common_suffix_len(&leaf.text, rest);
            matched.suffix += shared;
            break;
        }
        matched
    }

    /// Share complete leaves only. Coalesce a small splice with a neighbor
    /// so repeated single-character edits cannot create unbounded fragments.
    /// Returns the snapshot and the number of newly stored UTF-8 bytes.
    pub(super) fn splice(&self, text: &str, edges: Edges) -> (Self, usize) {
        let mut start = 0;
        let mut end = text.len();
        let mut left = 0;
        let mut right = self.leaves.len();
        while left < right && start + self.leaves[left].text.len() <= edges.prefix {
            start += self.leaves[left].text.len();
            left += 1;
        }
        let limit = start.max(text.len() - edges.suffix);
        while right > left && self.leaves[right - 1].text.len() <= end - limit {
            right -= 1;
            end -= self.leaves[right].text.len();
        }
        if end - start < LEAF && start != end {
            if left > 0 {
                left -= 1;
                start -= self.leaves[left].text.len();
            } else if right < self.leaves.len() {
                end += self.leaves[right].text.len();
                right += 1;
            }
        }
        let mut leaves = SmallVec::with_capacity(
            left + (end - start).div_ceil(LEAF) + self.leaves.len() - right,
        );
        leaves.extend(self.leaves[..left].iter().cloned());
        let mut middle = &text[start..end];
        while !middle.is_empty() {
            let size = if middle.len() > 2 * LEAF {
                middle.floor_char_boundary(LEAF)
            } else {
                middle.len()
            };
            let (chunk, rest) = middle.split_at(size);
            leaves.push(Leaf {
                text: Arc::from(chunk),
                breaks: chunk.bytes().filter(|byte| *byte == b'\n').count(),
            });
            middle = rest;
        }
        leaves.extend(self.leaves[right..].iter().cloned());
        (
            Self {
                leaves,
                len: text.len(),
            },
            end - start,
        )
    }

    pub(super) fn paragraph_count(&self) -> usize {
        1 + self.leaves.iter().map(|leaf| leaf.breaks).sum::<usize>()
    }
}

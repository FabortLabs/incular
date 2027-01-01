//! Persistent AVL rope. Leaves always end on UTF-8 boundaries. A splice
//! replaces two boundary leaves and O(log n) internal nodes; old roots
//! held by layout, observers and undo remain valid.
use std::{borrow::Cow, ops::Range, sync::Arc};

const BLOCK: usize = 4096;
#[derive(Clone, Debug)]
pub(crate) struct Rope(Arc<Node>);
#[derive(Debug)]
struct Node {
    len: usize,
    breaks: usize,
    units: usize,
    height: u8,
    kind: Kind,
}
#[derive(Debug)]
enum Kind {
    Leaf(Box<str>),
    Branch(Rope, Rope),
}

impl Rope {
    pub fn new(text: &str) -> Self {
        Self::build([text, "", ""])
    }
    /// The rope of the parts one after another. They are copied only into
    /// its leaves, so a long paste is not in memory once more as a whole.
    fn build(parts: [&str; 3]) -> Self {
        let len = parts.iter().map(|part| part.len()).sum();
        if len <= BLOCK {
            let mut text = String::with_capacity(len);
            text.extend(parts);
            return Self::block(text.into_boxed_str());
        }
        let mut left = len / 2;
        let halves = parts.map(|part| {
            // Every part starts at a scalar, so this is also the boundary
            // in the whole text.
            let mid = part.floor_char_boundary(left);
            left = left.saturating_sub(part.len());
            part.split_at(mid)
        });
        Self::join(
            Self::build(halves.map(|(head, _)| head)),
            Self::build(halves.map(|(_, tail)| tail)),
        )
    }
    fn block(text: Box<str>) -> Self {
        Self(Arc::new(Node {
            len: text.len(),
            units: utf16_len(&text),
            breaks: text.matches('\n').count(),
            height: 1,
            kind: Kind::Leaf(text),
        }))
    }
    pub fn len(&self) -> usize {
        self.0.len
    }
    pub fn breaks(&self) -> usize {
        self.0.breaks
    }
    pub fn identical(&self, b: &Self) -> bool {
        Arc::ptr_eq(&self.0, &b.0)
    }
    fn pair(&self) -> (&Self, &Self) {
        let Kind::Branch(a, b) = &self.0.kind else {
            unreachable!("AVL rotation requires a branch")
        };
        (a, b)
    }
    fn node(a: Self, b: Self) -> Self {
        debug_assert!(a.0.height.abs_diff(b.0.height) <= 1);
        Self(Arc::new(Node {
            len: a.len() + b.len(),
            units: a.0.units + b.0.units,
            breaks: a.breaks() + b.breaks(),
            height: 1 + a.0.height.max(b.0.height),
            kind: Kind::Branch(a, b),
        }))
    }
    fn balance(a: Self, b: Self) -> Self {
        if a.0.height > b.0.height + 1 {
            let (l, r) = a.pair();
            if l.0.height >= r.0.height {
                return Self::node(l.clone(), Self::node(r.clone(), b));
            }
            let (x, y) = r.pair();
            return Self::node(Self::node(l.clone(), x.clone()), Self::node(y.clone(), b));
        }
        if b.0.height > a.0.height + 1 {
            let (l, r) = b.pair();
            if r.0.height >= l.0.height {
                return Self::node(Self::node(a, l.clone()), r.clone());
            }
            let (x, y) = l.pair();
            return Self::node(Self::node(a, x.clone()), Self::node(y.clone(), r.clone()));
        }
        Self::node(a, b)
    }
    fn join(a: Self, b: Self) -> Self {
        if a.len() == 0 {
            return b;
        }
        if b.len() == 0 {
            return a;
        }
        if a.0.height > b.0.height + 1 {
            let (l, r) = a.pair();
            return Self::balance(l.clone(), Self::join(r.clone(), b));
        }
        if b.0.height > a.0.height + 1 {
            let (l, r) = b.pair();
            return Self::balance(Self::join(a, l.clone()), r.clone());
        }
        Self::node(a, b)
    }
    fn split(&self, i: usize) -> (Self, Self) {
        if i == 0 {
            return (Self::new(""), self.clone());
        }
        if i == self.len() {
            return (self.clone(), Self::new(""));
        }
        match &self.0.kind {
            Kind::Leaf(s) => (Self::new(&s[..i]), Self::new(&s[i..])),
            Kind::Branch(a, b) if i < a.len() => {
                let (l, r) = a.split(i);
                (l, Self::join(r, b.clone()))
            }
            Kind::Branch(a, b) => {
                let (l, r) = b.split(i - a.len());
                (Self::join(a.clone(), l), r)
            }
        }
    }
    pub fn leaf(&self, i: usize) -> (usize, &str) {
        match &self.0.kind {
            Kind::Leaf(s) => (0, s),
            Kind::Branch(a, b) if i < a.len() => a.leaf(i),
            Kind::Branch(a, b) => {
                let (p, s) = b.leaf(i - a.len());
                (a.len() + p, s)
            }
        }
    }
    /// Whether every scalar is one byte, so that bytes are UTF-16 units too.
    fn is_ascii(&self) -> bool {
        self.0.units == self.0.len
    }
    pub fn units_before(&self, byte: usize) -> usize {
        match &self.0.kind {
            _ if self.is_ascii() => byte,
            Kind::Leaf(s) => utf16_len(&s[..byte]),
            Kind::Branch(a, _) if byte <= a.len() => a.units_before(byte),
            Kind::Branch(a, b) => a.0.units + b.units_before(byte - a.len()),
        }
    }
    pub fn project(
        &self,
        units: usize,
        affinity: crate::TextAffinity,
    ) -> Option<(usize, Option<crate::TextRange>)> {
        match &self.0.kind {
            _ if self.is_ascii() => (units <= self.len()).then_some((units, None)),
            Kind::Leaf(s) => crate::project_flutter_caret(s, units, affinity),
            Kind::Branch(a, _) if units <= a.0.units => a.project(units, affinity),
            Kind::Branch(a, b) => {
                let (i, split) = b.project(units - a.0.units, affinity)?;
                Some((
                    i + a.len(),
                    split.map(|r| crate::TextRange::new(r.start + a.len(), r.end + a.len())),
                ))
            }
        }
    }
    pub fn floor(&self, i: usize) -> usize {
        let (p, s) = self.leaf(i);
        p + s.floor_char_boundary(i - p)
    }
    fn chunks(&self, mut range: Range<usize>) -> impl Iterator<Item = &str> {
        std::iter::from_fn(move || {
            if range.is_empty() {
                return None;
            }
            let (base, leaf) = self.leaf(range.start);
            let start = range.start - base;
            range.start = range.end.min(base + leaf.len());
            Some(&leaf[start..range.start - base])
        })
    }
    pub fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        let len = range.len();
        let mut chunks = self.chunks(range);
        let first = chunks.next().unwrap_or_default();
        if first.len() == len {
            return Cow::Borrowed(first);
        }
        let mut out = String::with_capacity(len);
        out.push_str(first);
        out.extend(chunks);
        Cow::Owned(out)
    }
    pub fn byte(&self, i: usize) -> u8 {
        let (p, s) = self.leaf(i);
        s.as_bytes()[i - p]
    }
    pub fn line_end(&self, i: usize) -> usize {
        match &self.0.kind {
            _ if self.breaks() == 0 => self.len(),
            Kind::Leaf(s) => s[i..].find('\n').map_or(s.len(), |j| i + j),
            Kind::Branch(a, b) => {
                if i < a.len() {
                    let j = a.line_end(i);
                    if j < a.len() {
                        return j;
                    }
                }
                a.len() + b.line_end(i.saturating_sub(a.len()))
            }
        }
    }
    pub fn line_start(&self, i: usize) -> usize {
        match &self.0.kind {
            _ if self.breaks() == 0 => 0,
            Kind::Leaf(s) => s[..i].rfind('\n').map_or(0, |j| j + 1),
            Kind::Branch(a, b) => {
                if i > a.len() {
                    let j = b.line_start(i - a.len());
                    if j > 0 {
                        return a.len() + j;
                    }
                }
                a.line_start(i.min(a.len()))
            }
        }
    }

    /// The grapheme containing a byte of the document. A leaf always
    /// contains whole scalars, but its edges can split a cluster.
    pub fn grapheme(&self, i: usize) -> Range<usize> {
        let (base, leaf) = self.leaf(i);
        let byte = base + leaf.floor_char_boundary(i - base);
        let probe = |start, text: &str, whole_line: bool| {
            use crate::boundary::character_in_slice;

            let position = (byte - start) as isize;
            let (left, right) = if whole_line || start == 0 {
                character_in_slice::<true>(text, position)
            } else {
                character_in_slice::<false>(text, position)
            };
            let (left, right) = (left?, right?);
            (whole_line || right < text.len() || start + right == self.len())
                .then_some(start + left..start + right)
        };
        if let Some(range) = probe(base, leaf, false) {
            return range;
        }

        // Near a seam try a small neighborhood before joining a long
        // line. Its size is only a cost limit, never a segmentation rule.
        let mut buffer = [0; 64];
        let from = self.floor(byte.saturating_sub(buffer.len() / 2));
        let to = self.floor(from + buffer.len());
        let mut len = 0;
        for chunk in self.chunks(from..to) {
            buffer[len..len + chunk.len()].copy_from_slice(chunk.as_bytes());
            len += chunk.len();
        }
        let context = str::from_utf8(&buffer[..len]).expect("chunks are whole UTF-8 strings");
        if let Some(range) = probe(from, context, false) {
            return range;
        }

        // LF is a guaranteed break after the newline, including CRLF.
        // Keep the full context for e.g. long regional-indicator sequences.
        let start = self.line_start(byte);
        let end = (self.line_end(byte) + 1).min(self.len());
        probe(start, &self.slice(start..end), true)
            .expect("a complete line supplies both grapheme boundaries")
    }

    pub fn step(&self, i: usize, forward: bool) -> usize {
        if forward {
            if i >= self.len() {
                return self.len();
            }
            self.grapheme(i).end
        } else {
            self.floor(i)
                .checked_sub(1)
                .map_or(0, |byte| self.grapheme(byte).start)
        }
    }

    pub fn splice(&self, r: Range<usize>, insert: &str) -> (Self, usize) {
        // Repack adjacent boundary leaves even for zero-width inserts at
        // a leaf seam so a run of keystrokes cannot create tiny leaves.
        let (start, left) = self.leaf(r.start.saturating_sub(1));
        let (right_start, right) = self.leaf(r.end);
        let end = right_start + right.len();
        let fragment = [
            &left[..r.start - start],
            insert,
            &right[r.end - right_start..],
        ];
        let copied = fragment.iter().map(|part| part.len()).sum();
        let (head, _) = self.split(start);
        let (_, tail) = self.split(end);
        (
            Self::join(Self::join(head, Self::build(fragment)), tail),
            copied,
        )
    }
    pub fn same(&self, b: &Self) -> bool {
        if self.identical(b) {
            return true;
        }
        if self.len() != b.len() {
            return false;
        }
        match (&self.0.kind, &b.0.kind) {
            (Kind::Leaf(a), Kind::Leaf(b)) => a == b,
            (Kind::Branch(a, b), Kind::Branch(c, d)) if b.identical(d) => a.same(c),
            (Kind::Branch(a, b), Kind::Branch(c, d)) if a.len() == c.len() => {
                a.same(c) && b.same(d)
            }
            // Rotations or repacking may have moved a leaf boundary.
            // Equality can stop without locating the first differing byte.
            _ => {
                Source::Tree(self).matching::<false>(Source::Tree(b), (0, 0), self.len(), |_, _| 0)
                    == self.len()
            }
        }
    }
}

/// Reads the lines of a rope in order. It descends once for each leaf, not
/// for each line.
pub(crate) struct Lines<'a> {
    root: &'a Rope,
    base: usize,
    leaf: &'a str,
}
impl<'a> Lines<'a> {
    pub fn new(root: &'a Rope) -> Self {
        Self {
            root,
            base: 0,
            leaf: "",
        }
    }
    /// The line from `start` up to its break or the end of the text.
    pub fn from(&mut self, start: usize) -> Cow<'a, str> {
        if !(self.base..self.base + self.leaf.len()).contains(&start) {
            (self.base, self.leaf) = self.root.leaf(start);
        }
        let rest = &self.leaf[start - self.base..];
        match rest.find('\n') {
            Some(end) => Cow::Borrowed(&rest[..end]),
            None => {
                let next = self.base + self.leaf.len();
                self.root.slice(start..self.root.line_end(next))
            }
        }
    }
}

/// The UTF-16 units of `text`: one for each scalar, two for one of four
/// bytes. Counting the bytes that say so goes many at a time.
pub(crate) fn utf16_len(text: &str) -> usize {
    // A chunk is short enough for its count to fit in a byte.
    text.as_bytes()
        .chunks(127)
        .map(|chunk| {
            let units = |&byte: &u8| u8::from(byte & 0xc0 != 0x80) + u8::from(byte >= 0xf0);
            usize::from(chunk.iter().map(units).sum::<u8>())
        })
        .sum()
}

/// A borrowed input can be a contiguous paragraph source or a persistent
/// editor. Identical subtrees match as a unit, including after rotations
/// have put them at different depths in the two trees.
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Flat(&'a str),
    Tree(&'a Rope),
}
impl<'a> Source<'a> {
    pub fn len(self) -> usize {
        match self {
            Self::Flat(s) => s.len(),
            Self::Tree(r) => r.len(),
        }
    }
    pub fn byte(self, i: usize) -> u8 {
        match self {
            Self::Flat(s) => s.as_bytes()[i],
            Self::Tree(r) => r.byte(i),
        }
    }
    fn height(self) -> u8 {
        match self {
            Self::Flat(_) => 1,
            Self::Tree(root) => root.0.height,
        }
    }

    fn leaf_bytes<const BACK: bool>(self, skip: usize, len: usize) -> &'a [u8] {
        let bytes = match self {
            Self::Flat(s) => s.as_bytes(),
            Self::Tree(root) => match &root.0.kind {
                Kind::Leaf(s) => s.as_bytes(),
                Kind::Branch(..) => unreachable!("both sources have leaf height"),
            },
        };
        let start = if BACK { bytes.len() - skip - len } else { skip };
        &bytes[start..start + len]
    }

    // Compare aligned byte ranges from the front or back. Descend the
    // taller tree first so neither side splits a potentially shared node.
    // The first differing byte need not be a scalar boundary.
    fn matching<const BACK: bool>(
        self,
        other: Self,
        (i, j): (usize, usize),
        len: usize,
        mismatch: impl Fn(&[u8], &[u8]) -> usize + Copy,
    ) -> usize {
        if i == j
            && let (Self::Tree(a), Self::Tree(b)) = (self, other)
            && a.identical(b)
        {
            return len;
        }
        let (a, b, i, j) = if self.height() < other.height() {
            (other, self, j, i)
        } else {
            (self, other, i, j)
        };
        if let Self::Tree(root) = a
            && let Kind::Branch(left, right) = &root.0.kind
        {
            let (first, second) = if BACK { (right, left) } else { (left, right) };
            if i >= first.len() {
                return Self::Tree(second).matching::<BACK>(b, (i - first.len(), j), len, mismatch);
            }
            let take = len.min(first.len() - i);
            let matched = Self::Tree(first).matching::<BACK>(b, (i, j), take, mismatch);
            if matched < take || take == len {
                return matched;
            }
            return take
                + Self::Tree(second).matching::<BACK>(b, (0, j + take), len - take, mismatch);
        }
        let a = a.leaf_bytes::<BACK>(i, len);
        let b = b.leaf_bytes::<BACK>(j, len);
        if a == b { len } else { mismatch(a, b) }
    }

    pub fn edges(self, old: &'a Rope) -> (usize, usize) {
        let limit = self.len().min(old.len());
        let old = Self::Tree(old);
        let prefix = self.matching::<false>(old, (0, 0), limit, common_prefix_len);
        if prefix == self.len() && prefix == old.len() {
            return (prefix, prefix);
        }
        // Repeated text permits the prefix and suffix to overlap.
        let suffix = self.matching::<true>(old, (0, 0), limit, common_suffix_len);
        (prefix, suffix)
    }
}

/// Bytes that end both `left` and `right`.
pub(crate) fn common_suffix_len(left: &[u8], right: &[u8]) -> usize {
    let mut suffix = 0;
    for (a, b) in left.rchunks(64).zip(right.rchunks(64)) {
        if a == b {
            suffix += a.len();
        } else {
            return suffix
                + a.iter()
                    .rev()
                    .zip(b.iter().rev())
                    .take_while(|(x, y)| x == y)
                    .count();
        }
    }
    suffix
}

/// Bytes that start both `left` and `right`.
pub(crate) fn common_prefix_len(left: &[u8], right: &[u8]) -> usize {
    let mut prefix = 0;
    for (a, b) in left.chunks(64).zip(right.chunks(64)) {
        if a == b {
            prefix += a.len();
        } else {
            return prefix + a.iter().zip(b).take_while(|(x, y)| x == y).count();
        }
    }
    prefix
}

impl Rope {
    pub fn reconcile(&self, s: &str, edges: (usize, usize)) -> (Self, usize) {
        if edges.0 == s.len() && self.len() == s.len() {
            return (self.clone(), 0);
        }
        let start = s.floor_char_boundary(edges.0);
        let suffix = edges.1.min(self.len().min(s.len()) - start);
        let end = s.ceil_char_boundary(s.len() - suffix);
        self.splice(start..self.len() - (s.len() - end), &s[start..end])
    }
}

#[cfg(test)]
#[path = "../tests/unit/rope.rs"]
mod tests;

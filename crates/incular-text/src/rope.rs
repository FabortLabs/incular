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
        if text.len() <= BLOCK {
            return Self::block(text.into());
        }
        let mid = text.floor_char_boundary(text.len() / 2);
        Self::join(Self::new(&text[..mid]), Self::new(&text[mid..]))
    }
    fn block(text: Box<str>) -> Self {
        Self(Arc::new(Node {
            len: text.len(),
            units: text.encode_utf16().count(),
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
    pub fn units_before(&self, byte: usize) -> usize {
        match &self.0.kind {
            Kind::Leaf(s) => s[..byte].encode_utf16().count(),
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
        let copied = r.start - start + insert.len() + end - r.end;
        let mut fragment = String::with_capacity(copied);
        fragment.push_str(&left[..r.start - start]);
        fragment.push_str(insert);
        fragment.push_str(&right[r.end - right_start..]);
        let (head, _) = self.split(start);
        let (_, tail) = self.split(end);
        (
            Self::join(
                Self::join(
                    head,
                    if copied <= BLOCK {
                        Self::block(fragment.into_boxed_str())
                    } else {
                        Self::new(&fragment)
                    },
                ),
                tail,
            ),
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
        let mut i = 0;
        while i < self.len() {
            let (p, s) = self.leaf(i);
            let (q, t) = b.leaf(i);
            let n = (p + s.len()).min(q + t.len()) - i;
            if s.as_bytes()[i - p..i - p + n] != t.as_bytes()[i - q..i - q + n] {
                return false;
            }
            i += n;
        }
        true
    }
}

/// A borrowed input can be a legacy contiguous paragraph source or a
/// live persistent editor. Walk only leaf boundaries, skipping identical
/// spans by pointer and comparing all remaining bytes exactly.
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
    fn leaf(self, i: usize) -> (usize, &'a str) {
        match self {
            Self::Flat(s) => (0, s),
            Self::Tree(r) => r.leaf(i),
        }
    }
    pub fn byte(self, i: usize) -> u8 {
        match self {
            Self::Flat(s) => s.as_bytes()[i],
            Self::Tree(r) => r.byte(i),
        }
    }
    pub fn edges(self, old: &Rope) -> (usize, usize) {
        if matches!(self,Self::Tree(r) if r.identical(old)) {
            return (old.len(), old.len());
        }
        let limit = self.len().min(old.len());
        let mut prefix = 0;
        while prefix < limit {
            let (p, a) = self.leaf(prefix);
            let (q, b) = old.leaf(prefix);
            let n = (p + a.len()).min(q + b.len()) - prefix;
            let (a, b) = (
                &a.as_bytes()[prefix - p..prefix - p + n],
                &b.as_bytes()[prefix - q..prefix - q + n],
            );
            if !std::ptr::eq(a, b) && a != b {
                prefix += a.iter().zip(b).take_while(|(x, y)| x == y).count();
                break;
            }
            prefix += n;
        }
        if prefix == self.len() && prefix == old.len() {
            return (prefix, prefix);
        }
        let mut suffix = 0;
        while suffix < limit {
            let (i, j) = (self.len() - suffix, old.len() - suffix);
            let (p, a) = self.leaf(i - 1);
            let (q, b) = old.leaf(j - 1);
            let n = (i - p).min(j - q);
            let (a, b) = (
                &a.as_bytes()[i - p - n..i - p],
                &b.as_bytes()[j - q - n..j - q],
            );
            if !std::ptr::eq(a, b) && a != b {
                suffix += a
                    .iter()
                    .rev()
                    .zip(b.iter().rev())
                    .take_while(|(x, y)| x == y)
                    .count();
                break;
            }
            suffix += n;
        }
        (prefix, suffix)
    }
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

//! A document that can grow.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
    rc::Rc,
};

use incular_core::reactivity::DependencySource;

use crate::{
    Block,
    parse::{self, Definition, Parsed},
};

/// How many blocks are built together. A document that grows rebuilds its
/// last group and compares the others.
const GROUP: usize = 16;

pub(crate) type Group = Rc<Vec<Rc<Block>>>;

/// A Markdown text that grows in place.
///
/// [`push`](Self::push) parses again from the start of the last block only. The
/// blocks before it can no longer change, so a [`Markdown`](crate::Markdown)
/// that shows the document leaves them alone. Clones are the same document.
///
/// ```
/// use incular_markdown::{Markdown, MarkdownDocument};
///
/// let answer = MarkdownDocument::new();
/// let view = Markdown::document(&answer);
/// // As the pieces come in:
/// answer.push("The answer is ");
/// answer.push("**42**.");
/// assert_eq!(answer.text(), "The answer is **42**.");
/// # drop(view);
/// ```
#[derive(Clone, Default)]
pub struct MarkdownDocument {
    state: Rc<RefCell<State>>,
    changes: DependencySource,
}

#[derive(Default)]
struct State {
    source: String,
    /// Full groups of blocks that no longer change.
    groups: Vec<Group>,
    /// Blocks after the groups that no longer change either.
    settled: Vec<Rc<Block>>,
    /// The blocks that the next piece may still change.
    open: Vec<Rc<Block>>,
    /// Where the first of them starts.
    open_start: usize,
    definitions: HashMap<String, String>,
    /// Labels in brackets that stay text until something defines them.
    missing: HashSet<String>,
}

impl MarkdownDocument {
    /// An empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `text` at the end. The pieces may break anywhere, also within a
    /// word or a marker.
    pub fn push(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.source.push_str(text);
            state.parse_open();
        }
        self.changes.notify();
    }

    /// Replaces the text. One that begins with the present text costs as much
    /// as [`push`](Self::push).
    pub fn set(&self, text: &str) {
        if self.replace(text) {
            self.changes.notify();
        }
    }

    /// [`set`](Self::set) without telling the widgets that show it. Returns
    /// whether the text changed.
    pub(crate) fn replace(&self, text: &str) -> bool {
        let mut state = self.state.borrow_mut();
        match text.strip_prefix(state.source.as_str()) {
            Some("") => return false,
            Some(more) => state.source.push_str(more),
            None => {
                *state = State {
                    source: text.to_owned(),
                    ..State::default()
                };
            }
        }
        state.parse_open();
        true
    }

    /// Removes all text.
    pub fn clear(&self) {
        self.set("");
    }

    /// The text so far.
    #[must_use]
    pub fn text(&self) -> String {
        self.changes.track();
        self.state.borrow().source.clone()
    }

    /// The parsed blocks. A component that reads them while it builds is
    /// rebuilt when they change.
    #[must_use]
    pub fn blocks(&self) -> Vec<Rc<Block>> {
        self.changes.track();
        let state = self.state.borrow();
        let groups = state.groups.iter().flat_map(|group| group.iter());
        groups
            .chain(&state.settled)
            .chain(&state.open)
            .cloned()
            .collect()
    }

    /// The blocks in the groups they are built in.
    pub(crate) fn groups(&self) -> Vec<Group> {
        self.changes.track();
        let state = self.state.borrow();
        let mut groups = state.groups.clone();
        let rest: Vec<_> = state.settled.iter().chain(&state.open).cloned().collect();
        groups.extend(rest.chunks(GROUP).map(|blocks| Rc::new(blocks.to_vec())));
        groups
    }
}

impl fmt::Debug for MarkdownDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state.borrow();
        f.debug_struct("MarkdownDocument")
            .field("length", &state.source.len())
            .finish_non_exhaustive()
    }
}

impl State {
    fn parse_open(&mut self) {
        let parsed = self.parse_from(self.open_start);
        // A label is defined once its line is whole. Earlier text may have
        // waited for it, and then all of it is read again.
        let whole = self.source.rfind('\n').map_or(0, |end| end + 1);
        let mut is_awaited = false;
        for Definition {
            label,
            address,
            range,
        } in &parsed.definitions
        {
            if self.open_start + range.end <= whole && !self.definitions.contains_key(label) {
                is_awaited |= self.missing.contains(label);
                self.definitions.insert(label.clone(), address.clone());
            }
        }
        let parsed = if is_awaited {
            self.groups.clear();
            self.settled.clear();
            self.missing.clear();
            self.open_start = 0;
            self.parse_from(0)
        } else {
            parsed
        };
        self.settle(parsed);
    }

    fn parse_from(&self, start: usize) -> Parsed {
        parse::parse(&self.source[start..], |label| {
            self.definitions.get(label).cloned()
        })
    }

    /// Keeps the blocks that are final. That is all before the last one whose
    /// first line is whole: no later text can join that line to the block
    /// above it.
    fn settle(&mut self, parsed: Parsed) {
        let text = &self.source[self.open_start..];
        let last = parsed
            .blocks
            .iter()
            .rposition(|(_, start)| text[*start..].contains('\n'))
            .unwrap_or(0);
        let end = parsed.blocks.get(last).map_or(0, |(_, start)| {
            // The indentation belongs to the block.
            text[..*start].rfind('\n').map_or(0, |end| end + 1)
        });
        self.missing.extend(
            parsed
                .missing
                .into_iter()
                .filter(|(_, start)| *start < end)
                .map(|(label, _)| label),
        );
        let mut blocks = parsed.blocks.into_iter().map(|(block, _)| Rc::new(block));
        self.settled.extend(blocks.by_ref().take(last));
        self.open = blocks.collect();
        self.open_start += end;
        while self.settled.len() >= GROUP {
            let rest = self.settled.split_off(GROUP);
            self.groups
                .push(Rc::new(std::mem::replace(&mut self.settled, rest)));
        }
    }
}

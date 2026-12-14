use super::{TextEditingValue, TextRange, TextSelection};
use crate::rope::Rope;
use std::{cell::OnceCell, ops::Deref};

/// An immutable text root with independently editable ranges. Used by
/// runtime undo and paragraph layout without borrowing the controller.
#[derive(Clone, Debug)]
pub struct EditingSnapshot {
    pub(crate) root: Rope,
    pub selection: TextSelection,
    pub composing: Option<TextRange>,
}
impl PartialEq for EditingSnapshot {
    fn eq(&self, b: &Self) -> bool {
        self.selection == b.selection && self.composing == b.composing && self.same_text(b)
    }
}
impl Eq for EditingSnapshot {}
impl EditingSnapshot {
    #[must_use]
    pub fn len(&self) -> usize {
        self.root.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    #[must_use]
    pub fn same_text(&self, b: &Self) -> bool {
        self.root.same(&b.root)
    }
    #[must_use]
    pub fn value(&self) -> TextEditingValue {
        TextEditingValue {
            text: self.root.slice(0..self.len()).into_owned(),
            selection: self.selection,
            composing: self.composing,
        }
    }
}

// At least one representation is present. Small fields start and stay
// flat. Requesting a snapshot opts the value into persistent edits.
#[derive(Clone, Debug)]
pub(super) struct Stored {
    flat: OnceCell<TextEditingValue>,
    pub root: OnceCell<Rope>,
    pub selection: TextSelection,
    pub composing: Option<TextRange>,
    pub copied: usize,
}
impl Default for Stored {
    fn default() -> Self {
        TextEditingValue::default().into()
    }
}
impl From<TextEditingValue> for Stored {
    fn from(v: TextEditingValue) -> Self {
        Self {
            selection: v.selection,
            composing: v.composing,
            flat: v.into(),
            root: OnceCell::new(),
            copied: 0,
        }
    }
}
impl From<EditingSnapshot> for Stored {
    fn from(v: EditingSnapshot) -> Self {
        Self {
            selection: v.selection,
            composing: v.composing,
            flat: OnceCell::new(),
            root: v.root.into(),
            copied: 0,
        }
    }
}
impl Deref for Stored {
    type Target = TextEditingValue;
    fn deref(&self) -> &TextEditingValue {
        self.flat.get_or_init(|| self.snapshot().value())
    }
}
impl Stored {
    pub fn snapshot(&self) -> EditingSnapshot {
        EditingSnapshot {
            root: self
                .root
                .get_or_init(|| Rope::new(&self.flat.get().expect("flat initial value").text))
                .clone(),
            selection: self.selection,
            composing: self.composing,
        }
    }
    pub fn len(&self) -> usize {
        self.root.get().map_or_else(|| self.text.len(), Rope::len)
    }
    pub fn floor(&self, i: usize) -> usize {
        self.root
            .get()
            .map_or_else(|| self.text.floor_char_boundary(i), |r| r.floor(i))
    }
    pub fn owned(&self) -> TextEditingValue {
        self.flat
            .get()
            .cloned()
            .unwrap_or_else(|| self.snapshot().value())
    }
    pub fn units_before(&self, byte: usize) -> usize {
        self.root.get().map_or_else(
            || self.text[..byte].encode_utf16().count(),
            |r| r.units_before(byte),
        )
    }
    pub fn project(
        &self,
        units: usize,
        affinity: crate::TextAffinity,
    ) -> Option<(usize, Option<TextRange>)> {
        self.root.get().map_or_else(
            || crate::project_flutter_caret(&self.text, units, affinity),
            |r| r.project(units, affinity),
        )
    }
    pub fn materialized(&self) -> bool {
        self.flat.get().is_some()
    }
    // Call sync_flat once after all range changes (including IME cleanup).
    pub fn clamp_ranges(&mut self) {
        let base = self.floor(self.selection.base);
        self.selection = if self.selection.is_collapsed() {
            TextSelection::collapsed(base)
        } else {
            TextSelection::new(base, self.floor(self.selection.extent))
        };
        self.composing = self.composing.map(|r| {
            let start = self.floor(r.start);
            TextRange::new(start, self.floor(r.end).max(start))
        });
    }
    pub fn sync_flat(&mut self) {
        if let Some(flat) = self.flat.get_mut() {
            flat.selection = self.selection;
            flat.composing = self.composing;
        }
    }
    pub fn same(&self, b: &Self) -> bool {
        if self.len() != b.len() {
            return false;
        }
        match (self.root.get(), b.root.get()) {
            (None, None) => self.text == b.text,
            _ => self.snapshot().same_text(&b.snapshot()),
        }
    }
}
impl EditingSnapshot {
    #[doc(hidden)]
    #[must_use]
    pub fn grapheme_at(&self, position: isize) -> (Option<usize>, Option<usize>) {
        if position < 0 {
            return (None, Some(0));
        }
        let i = position as usize;
        if i >= self.len() {
            return (Some(self.len()), None);
        }
        let byte = self.root.floor(i);
        let start = self.root.line_start(byte);
        let end = (self.root.line_end(byte) + 1).min(self.len());
        let (l, r) = crate::TextBoundaryKind::Character
            .at(&self.root.slice(start..end), (i - start) as isize);
        (l.map(|v| v + start), r.map(|v| v + start))
    }
}
impl EditingSnapshot {
    pub(super) fn replaced(&self, range: TextRange, replacement: &str) -> (Stored, bool) {
        let removed = self.root.slice(range.as_range());
        let same_length = removed.encode_utf16().count() == replacement.encode_utf16().count();
        let (selection, composing) = super::remap_ranges(
            self.selection,
            self.composing,
            range,
            &removed,
            replacement,
            |i| self.root.floor(i),
        );
        let (root, copied) = self.root.splice(range.as_range(), replacement);
        let mut next = Stored::from(Self {
            root,
            selection,
            composing,
        });
        next.copied = copied;
        (next, same_length)
    }
}

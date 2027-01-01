//! The parsed document.

use std::{rc::Rc, sync::Arc};

/// One block of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        /// From 1, the largest, to 6.
        level: u8,
        text: Vec<Inline>,
    },
    Code {
        /// The word after the opening fence, such as `rust`. Empty without one.
        language: String,
        /// Without the line break at the end.
        text: String,
    },
    Quote(Vec<Rc<Block>>),
    List(List),
    Table(Table),
    /// A thematic break.
    Rule,
}

/// A piece of text in one style. HTML is part of the text, and a line break is
/// a `\n`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub is_strong: bool,
    pub is_emphasized: bool,
    pub is_struck: bool,
    pub is_code: bool,
    /// An `http`, `https` or `mailto` address. Links to anything else are
    /// plain text.
    pub link: Option<Arc<str>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// The number of the first item. `None` for a list with bullets.
    pub start: Option<u64>,
    /// Whether no blank line separates the items.
    pub is_tight: bool,
    pub items: Vec<Rc<ListItem>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListItem {
    /// Whether a task is done. `None` for an ordinary item.
    pub checked: Option<bool>,
    pub blocks: Vec<Rc<Block>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// One for each column.
    pub alignments: Vec<CellAlignment>,
    pub header: Vec<Vec<Inline>>,
    /// Every row has as many cells as the table has columns.
    pub rows: Vec<Vec<Vec<Inline>>>,
}

/// Where the text of a table column stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAlignment {
    /// At the start of the line, in the direction of the text.
    #[default]
    Start,
    Left,
    Center,
    Right,
}

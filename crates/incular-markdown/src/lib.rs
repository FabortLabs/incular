//! Markdown as widgets: unstyled, selectable, and cheap to extend while the
//! text streams in.
//!
//! ```
//! use incular_markdown::Markdown;
//!
//! let message = Markdown::new("# Hello\n\nThis is *Markdown*.");
//! # drop(message);
//! ```
//!
//! Give [`Markdown`] the whole text each time it grows, or keep a
//! [`MarkdownDocument`] and [`push`](MarkdownDocument::push) each new piece to
//! it. In both cases only the last block is parsed, built and laid out again.
//!
//! It reads CommonMark with tables, strikethrough, task lists and bare web
//! addresses. Text from a model or another person is safe to show: HTML stays
//! text, images load nothing and show their description, and only `http`,
//! `https` and `mailto` links can be followed.

mod block;
mod document;
mod parse;
mod style;
mod view;

pub use block::{Block, CellAlignment, Inline, List, ListItem, Table};
pub use document::MarkdownDocument;
pub use style::MarkdownStyle;
pub use view::Markdown;

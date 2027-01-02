//! How a node's text is laid out, for readers that move by character, word
//! and line.

use crate::{SemanticNodeId, TextSelection};
use incular_core::{Rect, TextDirection, Transform};
use std::{any::Any, ops::Range, sync::Arc};

/// The most characters one [`SemanticTextRun`] holds. A longer stretch of a
/// line is split, because readers count words within a run in one byte.
pub const MAX_TEXT_RUN_CHARACTERS: usize = u8::MAX as usize;

/// A user-perceived character of a [`SemanticTextRun`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticCharacter {
    /// UTF-8 bytes. Zero never occurs, and a longer character is split.
    pub length: u8,
    /// Where it begins, from the run's edge where reading begins.
    pub position: f32,
    pub width: f32,
}

/// A stretch of one visual line that reads in one direction.
///
/// The runs of a text are in reading order and cover it without gaps. A hard
/// line end belongs to the run before it. Empty text, and an empty last line,
/// have one empty run.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticTextRun {
    /// UTF-8 offsets in the node's text.
    pub range: Range<usize>,
    /// In the layout's own coordinates.
    pub bounds: Rect,
    pub direction: TextDirection,
    /// Whether the run is the first of its line.
    pub starts_line: bool,
    pub characters: Vec<SemanticCharacter>,
    /// Indexes into `characters` at which a word begins.
    pub word_starts: Vec<u8>,
}

/// A visual line of a text, as far as it takes to tell whether it is new.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticTextLine {
    /// The same for as long as the line reads and looks the same and its
    /// layout is kept. `None` if that can't be told.
    pub identity: Option<u64>,
    /// UTF-8 offset in the node's text.
    pub start: usize,
    pub top: f32,
}

/// Takes a laid-out text apart. Each method is given the node's text.
pub trait SemanticTextLines {
    fn lines(&self, text: &str) -> Vec<SemanticTextLine>;

    /// The runs of some of those lines.
    fn runs(&self, text: &str, lines: Range<usize>) -> Vec<SemanticTextRun>;
}

/// The text of one node. Comparing `layout`, `transform` and `selection` tells
/// whether a reader has to hear of it again, so the lines are taken apart on demand.
pub struct SemanticText<'a> {
    pub node: SemanticNodeId,
    /// The same allocation for as long as the text is laid out the same way.
    pub layout: Arc<dyn Any>,
    /// From the layout's coordinates to the window's.
    pub transform: Transform,
    /// What is selected, where the node itself does not say so.
    pub selection: Option<TextSelection>,
    pub lines: &'a dyn SemanticTextLines,
}

/// Gives the texts in a window to a reader that is active.
pub trait SemanticTextSource {
    fn visit_semantic_texts(&self, visit: &mut dyn FnMut(SemanticText<'_>));
}

/// A source without any text, for a window that shows nothing.
impl SemanticTextSource for () {
    fn visit_semantic_texts(&self, _: &mut dyn FnMut(SemanticText<'_>)) {}
}

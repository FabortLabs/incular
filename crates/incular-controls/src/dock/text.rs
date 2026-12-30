//! A layout as one line of text, to save and read back.
//!
//! ```text
//! row(0.25 tabs(files,*search),0.75 column(0.7 tabs(*main.rs),0.3 tabs(*log)));float(40 60 320 240 help)
//! ```

use std::{
    fmt::{self, Display, Write as _},
    hash::Hash,
    str::FromStr,
};

use incular_config::Axis;
use incular_core::{Offset, Rect, Size};

use super::layout::{DockLayout, DockNode, DockNodeKind, FloatingPane};

/// Text that is not a saved [`DockLayout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a saved dock layout: unexpected text at byte {at}")]
pub struct DockLayoutParseError {
    /// Where the text stops making sense.
    pub at: usize,
}

/// Deeper text than this is not a layout a user made.
const MAX_DEPTH: usize = 64;

impl<K: Display + Clone + Eq + Hash> Display for DockLayout<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(root) = self.root() {
            write_node(root, f)?;
        }
        for entry in self.floating() {
            let Rect { origin, size } = entry.rect;
            write!(
                f,
                ";float({} {} {} {} ",
                origin.x.round(),
                origin.y.round(),
                size.width.round().max(1.),
                size.height.round().max(1.)
            )?;
            write_pane(&entry.pane, f)?;
            f.write_char(')')?;
        }
        Ok(())
    }
}

fn write_node<K: Display>(node: &DockNode<K>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match node.kind() {
        DockNodeKind::Tabs { panes, active } => {
            f.write_str("tabs(")?;
            for (index, pane) in panes.iter().enumerate() {
                if index > 0 {
                    f.write_char(',')?;
                }
                if index == *active {
                    f.write_char('*')?;
                }
                write_pane(pane, f)?;
            }
        }
        DockNodeKind::Split { axis, children } => {
            f.write_str(match axis {
                Axis::Horizontal => "row(",
                Axis::Vertical => "column(",
            })?;
            for (index, child) in children.iter().enumerate() {
                if index > 0 {
                    f.write_char(',')?;
                }
                // Four digits are a tenth of a pixel in 1000.
                write!(f, "{} ", (child.share() * 1e4).round().max(1.) / 1e4)?;
                write_node(child, f)?;
            }
        }
    }
    f.write_char(')')
}

/// Writes a pane's name with a backslash before anything the format uses.
fn write_pane(pane: &impl Display, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    struct Escaped<'a, 'b>(&'a mut fmt::Formatter<'b>);
    impl fmt::Write for Escaped<'_, '_> {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            for character in text.chars() {
                if matches!(character, '\\' | ',' | '(' | ')' | '*') {
                    self.0.write_char('\\')?;
                }
                self.0.write_char(character)?;
            }
            Ok(())
        }
    }
    write!(Escaped(f), "{pane}")
}

impl<K: Clone + Eq + Hash + FromStr> FromStr for DockLayout<K> {
    type Err = DockLayoutParseError;

    /// Reads a saved layout and leaves out every pane whose name `K` does not
    /// parse, such as one that a newer version of the app removed.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text, |name| name.parse().ok())
    }
}

impl<K: Clone + Eq + Hash> DockLayout<K> {
    /// Reads a saved layout. `pane` turns each saved name back into a pane;
    /// the ones it returns `None` for are left out and the rest closes up.
    ///
    /// # Errors
    /// The text was not written by this type's `to_string`.
    pub fn parse(
        text: &str,
        pane: impl FnMut(&str) -> Option<K>,
    ) -> Result<Self, DockLayoutParseError> {
        let mut parser = Parser { text, at: 0, pane };
        let root = if text.is_empty() || text.starts_with(';') {
            None
        } else {
            Some(parser.node(0)?)
        };
        let mut floating = Vec::new();
        while parser.at < text.len() {
            parser.expect(";float(")?;
            let mut numbers = [0.; 4];
            for number in &mut numbers {
                *number = parser.number()?;
            }
            let pane = parser.pane()?;
            parser.expect(")")?;
            let [x, y, width, height] = numbers;
            if let (Some(pane), Some(size)) = (pane, Size::maybe_new(width, height)) {
                floating.push(FloatingPane {
                    pane,
                    rect: Rect::from_origin_size(Offset::new(x, y), size),
                });
            }
        }
        Ok(Self::from_parts(root, floating))
    }
}

struct Parser<'a, F> {
    text: &'a str,
    at: usize,
    pane: F,
}

impl<F> Parser<'_, F> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn fail<T>(&self) -> Result<T, DockLayoutParseError> {
        Err(DockLayoutParseError { at: self.at })
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn expect(&mut self, token: &str) -> Result<(), DockLayoutParseError> {
        if self.eat(token) { Ok(()) } else { self.fail() }
    }

    /// A finite number and the space after it.
    fn number(&mut self) -> Result<f32, DockLayoutParseError> {
        let Some((number, _)) = self.rest().split_once(' ') else {
            return self.fail();
        };
        match number.parse::<f32>() {
            Ok(value) if value.is_finite() => {
                self.at += number.len() + 1;
                Ok(value)
            }
            _ => self.fail(),
        }
    }

    fn pane<K>(&mut self) -> Result<Option<K>, DockLayoutParseError>
    where
        F: FnMut(&str) -> Option<K>,
    {
        let mut name = String::new();
        let mut characters = self.text[self.at..].chars();
        loop {
            match characters.next() {
                Some('\\') => match characters.next() {
                    Some(character) => name.push(character),
                    None => return self.fail(),
                },
                Some(',' | ')') => break,
                Some('(' | '*') | None => return self.fail(),
                Some(character) => name.push(character),
            }
        }
        // The character that ended the name is one byte and stays unread.
        self.at = self.text.len() - characters.as_str().len() - 1;
        Ok((self.pane)(&name))
    }

    fn node<K>(&mut self, depth: usize) -> Result<DockNode<K>, DockLayoutParseError>
    where
        F: FnMut(&str) -> Option<K>,
    {
        if depth > MAX_DEPTH {
            return self.fail();
        }
        if self.eat("tabs(") {
            let mut panes = Vec::new();
            let mut active = 0;
            loop {
                let shown = self.eat("*");
                if let Some(pane) = self.pane()? {
                    if shown {
                        active = panes.len();
                    }
                    panes.push(pane);
                }
                if self.eat(")") {
                    return Ok(DockNode::tabs(panes).active(active));
                }
                self.expect(",")?;
            }
        }
        let axis = if self.eat("row(") {
            Axis::Horizontal
        } else if self.eat("column(") {
            Axis::Vertical
        } else {
            return self.fail();
        };
        let mut children = Vec::new();
        loop {
            let share = self.number()?;
            children.push(self.node(depth + 1)?.weight(share));
            if self.eat(")") {
                return Ok(DockNode::split(axis, children));
            }
            self.expect(",")?;
        }
    }
}

//! Answers iOS's questions about where text is, from the places of the
//! characters, by the rules of Flutter's `FlutterTextInputView`.

use incular_core::{Offset, Rect, Size, TextDirection};
use incular_platform::FlutterSelectionRect;
use std::ops::Range;

/// The visible characters of a field, in its coordinates and in text order.
/// Positions are UTF-16 code units.
#[derive(Clone, Debug, Default)]
pub struct CharacterRects(Vec<FlutterSelectionRect>);

impl CharacterRects {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes the characters of a field after its layout.
    pub fn set(&mut self, characters: &[FlutterSelectionRect]) {
        self.0.clear();
        self.0.extend_from_slice(characters);
    }

    /// Text went in at `at`. Until the field is laid out again, each of its
    /// code units is where the character after it was.
    pub fn insert(&mut self, at: usize, units: usize) {
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .flat_map(|character| {
                let positions = if character.position == at {
                    at..=at + units
                } else if character.position > at {
                    character.position + units..=character.position + units
                } else {
                    character.position..=character.position
                };
                positions.map(move |position| FlutterSelectionRect {
                    position,
                    ..character
                })
            })
            .collect();
    }

    /// The characters of `range`. An empty range has the character it is
    /// before, without a width.
    pub fn in_range(&self, range: Range<usize>) -> impl Iterator<Item = Rect> {
        let is_empty = range.start == range.end;
        self.0.iter().filter_map(move |character| {
            let mut bounds = character.bounds;
            if is_empty && character.position == range.start {
                bounds.size.width = 0.0;
                Some(bounds)
            } else {
                range.contains(&character.position).then_some(bounds)
            }
        })
    }

    fn at(&self, position: usize) -> Option<&FlutterSelectionRect> {
        self.0
            .iter()
            .find(|character| character.position == position)
    }

    /// The caret between the characters that begin at `before` and `after`.
    /// `upstream` keeps it with the former, which matters at the end of a
    /// line.
    #[must_use]
    pub fn caret(
        &self,
        before: Option<usize>,
        after: Option<usize>,
        upstream: bool,
    ) -> Option<Rect> {
        let before = before.and_then(|position| self.at(position));
        let after = after.and_then(|position| self.at(position));
        let (character, trailing) = match (before, after) {
            (Some(before), Some(_)) if upstream => (before, true),
            (_, Some(after)) => (after, false),
            (Some(before), None) => (before, true),
            (None, None) => return None,
        };
        Some(Rect::from_origin_size(
            Offset::new(edge(character, trailing), character.bounds.origin.y),
            Size::new(0.0, character.bounds.size.height),
        ))
    }

    /// The first line of `range` in a text of `length` code units. Without
    /// `whole` only its first character.
    #[must_use]
    pub fn first_line(&self, range: Range<usize>, length: usize, whole: bool) -> Option<Rect> {
        let next = |at: usize| self.0.get(at + 1);
        let first = self.0.iter().enumerate().position(|(at, character)| {
            character.position <= range.start
                && next(at).map_or(length, |next| next.position) > range.start
        })?;
        let mut line = self.0[first].bounds;
        if !whole {
            return Some(line);
        }
        for (character, following) in self.0[first..].iter().zip(&self.0[first + 1..]) {
            let bounds = character.bounds;
            // Lines of different scripts may overlap a little.
            let breaks = following.bounds.origin.y + following.bounds.size.height * 0.5
                > bounds.origin.y + bounds.size.height;
            if breaks || character.position + 1 >= range.end {
                break;
            }
            line = union(line, following.bounds);
        }
        Some(line)
    }

    /// The position in `range` closest to `point`, and whether it is the end
    /// of the character before it. `slack` is how far off vertically a line
    /// may be to count as the same.
    #[must_use]
    pub fn closest(&self, point: Offset, range: Range<usize>, slack: f32) -> Option<(usize, bool)> {
        let allows = |position| range.start <= position && position <= range.end;
        let mut best = None;
        for (at, character) in self.0.iter().enumerate() {
            if allows(character.position)
                && best.is_none_or(|best: usize| {
                    is_closer(point, character, false, &self.0[best], slack)
                })
            {
                best = Some(at);
            }
        }
        let best = best?;
        let mut closest = (self.0[best].position, false);
        // Its far side may fit better, or that of a neighbour: characters
        // may run right to left, and leave gaps.
        for character in &self.0[best.saturating_sub(1)..(best + 2).min(self.0.len())] {
            let end = character.position + 1;
            if allows(end) && is_closer(point, character, true, &self.0[best], slack) {
                closest = (end, true);
            }
        }
        Some(closest)
    }
}

fn union(first: Rect, second: Rect) -> Rect {
    let end = |rect: Rect| {
        (
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        )
    };
    let (left, top) = (
        first.origin.x.min(second.origin.x),
        first.origin.y.min(second.origin.y),
    );
    let ((right, bottom), (other_right, other_bottom)) = (end(first), end(second));
    Rect::from_origin_size(
        Offset::new(left, top),
        Size::new(
            right.max(other_right) - left,
            bottom.max(other_bottom) - top,
        ),
    )
}

/// The side a character starts on, or the one it ends on.
fn edge(character: &FlutterSelectionRect, trailing: bool) -> f32 {
    let bounds = character.bounds;
    if trailing == (character.direction == TextDirection::Ltr) {
        bounds.origin.x + bounds.size.width
    } else {
        bounds.origin.x
    }
}

/// Whether one side of `character` is closer to `point` than the start of
/// `other`. Flutter's engineers found the rules by trying a pencil: the
/// closer line wins, then the closer side. Below the text the side at the end
/// of the line wins, which selects all of it.
fn is_closer(
    point: Offset,
    character: &FlutterSelectionRect,
    trailing: bool,
    other: &FlutterSelectionRect,
    slack: f32,
) -> bool {
    let bounds = character.bounds;
    let bottom = bounds.origin.y + bounds.size.height;
    let is_rtl = character.direction == TextDirection::Rtl;
    let half = bounds.size.width * 0.5;
    let left = bounds.origin.x + if trailing != is_rtl { half } else { 0.0 };
    if (left..left + half).contains(&point.x) && (bounds.origin.y..bottom).contains(&point.y) {
        return true;
    }
    let distance = |of: &FlutterSelectionRect, trailing| {
        let middle = of.bounds.origin.y + of.bounds.size.height * 0.5;
        (
            (edge(of, trailing) - point.x).abs(),
            (middle - point.y).abs(),
        )
    };
    let (x, y) = distance(character, trailing);
    let (other_x, other_y) = distance(other, false);
    if y < other_y - slack {
        return true;
    }
    let is_farther = if is_rtl {
        bounds.origin.x < other.bounds.origin.x
    } else {
        bounds.origin.x + if trailing { bounds.size.width } else { 0.0 } > other.bounds.origin.x
    };
    (y - other_y).abs() <= slack
        && if point.y <= bottom {
            x < other_x
        } else {
            is_farther
        }
}

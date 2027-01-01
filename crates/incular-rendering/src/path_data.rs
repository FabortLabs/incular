//! SVG path data, the text of `<path d="…">`, as icon sets and design tools
//! write it.

use incular_core::Offset;

use crate::{ArcToPointOptions, Path, PathBuilder};

/// Why [`Path::from_svg`] stopped reading.
#[derive(Clone, Debug, PartialEq)]
pub struct PathDataError {
    position: usize,
    drawn: Path,
}

impl PathDataError {
    /// The byte of the text at which the mistake was found.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.position
    }

    /// The outline up to the mistake, which is what browsers draw.
    #[must_use]
    pub fn into_drawn(self) -> Path {
        self.drawn
    }
}

impl std::fmt::Display for PathDataError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "invalid SVG path data at byte {}: expected a command (`M L H V C S Q T A Z`) with all of its numbers",
            self.position
        )
    }
}

impl std::error::Error for PathDataError {}

impl Path {
    /// Reads SVG path data: `Path::from_svg("M5 12 H19 M12 5 V19")`.
    ///
    /// Takes every command, absolute and relative, with the short forms the
    /// format allows (`m1-2.5.5a2 2 0 013 3`).
    ///
    /// # Errors
    ///
    /// [`PathDataError`] at the first mistake. It keeps the outline read up
    /// to there.
    pub fn from_svg(data: &str) -> Result<Self, PathDataError> {
        let mut outline = Outline::default();
        let mut reader = SvgNumbers::new(data);
        let result = outline.read(&mut reader);
        let drawn = outline.path.build();
        match result {
            Some(()) => Ok(drawn),
            None => Err(PathDataError {
                position: reader.position(),
                drawn,
            }),
        }
    }
}

/// Reads the numbers of an SVG attribute, for path data here and for the
/// other attributes in `incular-svg`.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct SvgNumbers<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> SvgNumbers<'a> {
    #[must_use]
    pub const fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    /// The byte the next read starts at.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.at
    }

    /// The text that is still unread.
    #[must_use]
    pub fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// The next byte, without taking it.
    #[must_use]
    pub fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Takes `byte` if it is next.
    pub fn take(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte) && byte.is_ascii();
        self.at += usize::from(found);
        found
    }

    /// Takes the ASCII letters that are next: a command, a unit or a name.
    pub fn letters(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest
            .bytes()
            .position(|byte| !byte.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    pub fn skip_spaces(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    /// Skips spaces with at most one comma among them.
    pub fn skip_separator(&mut self) {
        self.skip_spaces();
        if self.take(b',') {
            self.skip_spaces();
        }
    }

    /// Whether a number follows the separator.
    #[must_use]
    pub fn has_number(&self) -> bool {
        let mut ahead = self.clone();
        ahead.skip_separator();
        ahead.number().is_some()
    }

    /// The next number, after an optional separator. `None` takes nothing
    /// but the separator. A number too large for `f32` counts as none.
    pub fn number(&mut self) -> Option<f64> {
        self.skip_separator();
        let bytes = self.text.as_bytes();
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let sign = |at: usize| at + usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
        let whole = sign(self.at);
        let mut end = digits(whole);
        let mut count = end - whole;
        if bytes.get(end) == Some(&b'.') {
            let fraction = digits(end + 1);
            count += fraction - end - 1;
            // `1.` is a one with nothing after its point.
            end = fraction;
        }
        if count == 0 {
            return None;
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            // `1em` is a one and a unit.
            let exponent = sign(end + 1);
            let after = digits(exponent);
            if after > exponent {
                end = after;
            }
        }
        let value: f64 = self.text[self.at..end].parse().ok()?;
        if !(value as f32).is_finite() {
            return None;
        }
        self.at = end;
        Some(value)
    }

    /// The next arc flag. It is one digit, which may touch what follows it.
    pub fn flag(&mut self) -> Option<bool> {
        self.skip_separator();
        let flag = match self.peek()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.at += 1;
        Some(flag)
    }
}

type Point = (f64, f64);

/// The control point a smooth curve continues from.
#[derive(Clone, Copy, Default)]
enum Last {
    #[default]
    Other,
    Cubic(Point),
    Quadratic(Point),
}

#[derive(Default)]
struct Outline {
    path: PathBuilder,
    /// The current point, in double precision so that long runs of relative
    /// commands do not drift.
    at: Point,
    start: Point,
    last: Last,
}

fn offset((x, y): Point) -> Option<Offset> {
    let offset = Offset::new(x as f32, y as f32);
    (offset.x.is_finite() && offset.y.is_finite()).then_some(offset)
}

impl Outline {
    /// Reads all of the text. `None` stops at a mistake.
    fn read(&mut self, reader: &mut SvgNumbers<'_>) -> Option<()> {
        let mut started = false;
        loop {
            reader.skip_spaces();
            let Some(letter) = reader.peek() else {
                return Some(());
            };
            let relative = letter.is_ascii_lowercase();
            let mut command = letter.to_ascii_uppercase();
            started |= command == b'M';
            if !started || !b"MLHVCSQTAZ".contains(&command) {
                return None;
            }
            reader.take(letter);
            if command == b'Z' {
                self.path.close();
                self.at = self.start;
                self.last = Last::Other;
                continue;
            }
            loop {
                let from = if relative { self.at } else { (0., 0.) };
                self.segment(command, from, reader)?;
                if command == b'M' {
                    // More points of a move are lines.
                    command = b'L';
                }
                if !reader.has_number() {
                    break;
                }
            }
        }
    }

    fn segment(&mut self, command: u8, from: Point, reader: &mut SvgNumbers<'_>) -> Option<()> {
        let mut point = || Some((from.0 + reader.number()?, from.1 + reader.number()?));
        let mirrored = |(x, y): Point| (2. * self.at.0 - x, 2. * self.at.1 - y);
        let mut last = Last::Other;
        let end;
        match command {
            b'M' => {
                end = point()?;
                self.path.move_to(offset(end)?);
                self.start = end;
            }
            b'L' => {
                end = point()?;
                self.path.line_to(offset(end)?);
            }
            b'H' => {
                end = (from.0 + reader.number()?, self.at.1);
                self.path.line_to(offset(end)?);
            }
            b'V' => {
                end = (self.at.0, from.1 + reader.number()?);
                self.path.line_to(offset(end)?);
            }
            b'C' | b'S' => {
                let first = match self.last {
                    _ if command == b'C' => point()?,
                    Last::Cubic(control) => mirrored(control),
                    _ => self.at,
                };
                let second = point()?;
                end = point()?;
                self.path
                    .cubic_to(offset(first)?, offset(second)?, offset(end)?);
                last = Last::Cubic(second);
            }
            b'Q' | b'T' => {
                let control = match self.last {
                    _ if command == b'Q' => point()?,
                    Last::Quadratic(control) => mirrored(control),
                    _ => self.at,
                };
                end = point()?;
                self.path.quadratic_to(offset(control)?, offset(end)?);
                last = Last::Quadratic(control);
            }
            _ => {
                let options = ArcToPointOptions {
                    radius: offset((reader.number()?, reader.number()?))?,
                    rotation_degrees: reader.number()? as f32,
                    large_arc: reader.flag()?,
                    clockwise: reader.flag()?,
                };
                end = (from.0 + reader.number()?, from.1 + reader.number()?);
                self.path.arc_to_point(offset(end)?, options);
            }
        }
        self.at = end;
        self.last = last;
        Some(())
    }
}

use std::{
    fmt,
    hash::BuildHasher as _,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak},
};

use incular_core::{
    Color, Size,
    fast_hash::{FastBuildHasher, FastHashMap},
};
use incular_rendering::DisplayList;

use crate::{
    draw::{draw, natural_size},
    xml::Tree,
};

/// Why a file is not an SVG picture.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SvgError {
    /// The bytes are not UTF-8 text.
    NotText,
    /// The bytes are a compressed `.svgz` file.
    Compressed,
    /// The outermost element is not `<svg>`.
    NotSvg {
        /// Its name.
        root: String,
    },
    /// The XML has a mistake.
    Syntax {
        /// The line it is on, from 1.
        line: u32,
        /// What is wrong.
        problem: &'static str,
    },
    /// The file is larger than any picture needs to be.
    TooLarge {
        /// The most that is read.
        limit: &'static str,
    },
    /// Elements are nested deeper than 128 levels.
    TooDeep {
        /// The line of the innermost one, from 1.
        line: u32,
    },
}

impl fmt::Display for SvgError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotText => formatter.write_str("the SVG file is not UTF-8 text"),
            Self::Compressed => {
                formatter.write_str("the SVG file is compressed (.svgz): unpack it with gzip first")
            }
            Self::NotSvg { root } => {
                write!(
                    formatter,
                    "expected an SVG file, but its first element is <{root}>"
                )
            }
            Self::Syntax { line, problem } => {
                write!(
                    formatter,
                    "the SVG file has a mistake on line {line}: {problem}"
                )
            }
            Self::TooLarge { limit } => {
                write!(formatter, "the SVG file is larger than {limit}")
            }
            Self::TooDeep { line } => {
                write!(
                    formatter,
                    "the SVG file nests elements too deeply on line {line}"
                )
            }
        }
    }
}

impl std::error::Error for SvgError {}

/// A part of SVG that a picture uses and that isn't drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SvgFeature {
    /// `<text>`. Turn text into outlines when exporting.
    Text,
    /// `<image>`: a photo or another picture inside the picture.
    Image,
    /// A `<pattern>`; the shape is drawn with the fallback color, if any.
    Pattern,
    /// A `filter`, such as a blur; the element is drawn without it.
    Filter,
    /// Arrowheads and other `marker-*` shapes; the line is drawn without.
    Marker,
    /// Animation; the picture is drawn as it is before it moves.
    Animation,
    /// HTML inside the picture.
    ForeignObject,
    /// `vector-effect="non-scaling-stroke"`; the line scales.
    NonScalingStroke,
    /// A reference to another file or web address. These are never loaded.
    ExternalReference,
    /// A style rule with a selector or an `@` rule that isn't read.
    StyleRule,
    /// Path data with a mistake; the path is drawn up to there.
    InvalidPath,
    /// A reference to an element that isn't in the file.
    MissingReference,
    /// A value that isn't read. The declaration before it holds, if any.
    Value,
    /// What is beyond the limits on elements, nesting and work.
    TooComplex,
}

impl fmt::Display for SvgFeature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Text => "<text> (turn it into outlines when exporting)",
            Self::Image => "<image>",
            Self::Pattern => "<pattern>",
            Self::Filter => "a filter",
            Self::Marker => "line markers",
            Self::Animation => "animation",
            Self::ForeignObject => "<foreignObject>",
            Self::NonScalingStroke => "vector-effect=\"non-scaling-stroke\"",
            Self::ExternalReference => "a reference to another file",
            Self::StyleRule => "a style rule",
            Self::InvalidPath => "the rest of a path after a mistake in its data",
            Self::MissingReference => "an element that is referred to and missing",
            Self::Value => "a value that isn't supported",
            Self::TooComplex => "parts beyond the limits",
        })
    }
}

/// The first place where a picture uses something that isn't drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkippedFeature {
    /// What isn't drawn.
    pub feature: SvgFeature,
    /// The line of the element, from 1.
    pub line: u32,
}

impl fmt::Display for SkippedFeature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} on line {}", self.feature, self.line)
    }
}

/// The colors an app gives a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SvgColors {
    /// What `currentColor` stands for. Black by default.
    pub current: Color,
    /// Draws the whole picture in this one color, keeping only how opaque
    /// each part is.
    pub tint: Option<Color>,
}

impl Default for SvgColors {
    fn default() -> Self {
        Self {
            current: Color::BLACK,
            tint: None,
        }
    }
}

/// An SVG picture, ready to draw at any size.
///
/// Clones share the picture, and reading a text again while its picture is in
/// use returns the same one. Reading checks the whole file, so drawing can't
/// fail.
#[derive(Clone)]
pub struct SvgPicture(Arc<Inner>);

/// Scales and colors a picture keeps its commands for. A picture is rarely
/// shown in more ways at once.
const KEPT_DRAWINGS: usize = 8;

struct Inner {
    source: Box<str>,
    size: Size,
    title: Option<Box<str>>,
    skipped: Box<[SkippedFeature]>,
    uses_current_color: bool,
    /// Drawings by scale and colors, the one used last at the end.
    drawings: Mutex<Vec<((u32, SvgColors), DisplayList)>>,
}

/// The pictures in use, by the hash of their text.
struct InUse {
    pictures: FastHashMap<u64, Vec<Weak<Inner>>>,
    /// How many hashes to reach before forgetting pictures that are gone.
    sweep_at: usize,
}

static IN_USE: LazyLock<Mutex<InUse>> = LazyLock::new(|| {
    Mutex::new(InUse {
        pictures: FastHashMap::default(),
        sweep_at: 64,
    })
});

/// Every update of the shared tables is one step, so a panic elsewhere
/// leaves them usable.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    fn read(source: &str) -> Result<Self, SvgError> {
        let tree = Tree::parse(source)?;
        let (width, height) = natural_size(&tree);
        let colors = SvgColors::default();
        let drawing = draw(&tree, 1., colors);
        let title = tree
            .children(Tree::ROOT)
            .map(|child| tree.element(child))
            .find(|child| child.name == "title")
            .map(|title| title.text.trim())
            .filter(|title| !title.is_empty())
            .map(Box::from);
        Ok(Self {
            source: source.into(),
            size: Size::new(width as f32, height as f32),
            title,
            skipped: drawing.skipped.into(),
            uses_current_color: drawing.uses_current_color,
            drawings: Mutex::new(vec![((1_f32.to_bits(), colors), drawing.commands)]),
        })
    }
}

impl InUse {
    fn find(&self, hash: u64, source: &str) -> Option<Arc<Inner>> {
        self.pictures
            .get(&hash)?
            .iter()
            .filter_map(Weak::upgrade)
            .find(|picture| *picture.source == *source)
    }

    fn add(&mut self, hash: u64, picture: &Arc<Inner>) {
        if self.pictures.len() >= self.sweep_at {
            self.pictures.retain(|_, same_hash| {
                same_hash.retain(|picture| picture.strong_count() > 0);
                !same_hash.is_empty()
            });
            self.sweep_at = (self.pictures.len() * 2).max(64);
        }
        let same_hash = self.pictures.entry(hash).or_default();
        same_hash.retain(|picture| picture.strong_count() > 0);
        same_hash.push(Arc::downgrade(picture));
    }
}

impl SvgPicture {
    /// Reads the text of an SVG file.
    ///
    /// Files need no trust: nothing outside the file is loaded, scripts are
    /// ignored, and size, nesting and the work a file asks for are limited.
    ///
    /// # Errors
    ///
    /// [`SvgError`] when the text is not XML with an `<svg>` element. Parts
    /// of SVG that aren't drawn are no error: debug builds log them, and
    /// [`Self::skipped`] lists them.
    pub fn parse(source: &str) -> Result<Self, SvgError> {
        let hash = FastBuildHasher::default().hash_one(source);
        if let Some(picture) = lock(&IN_USE).find(hash, source) {
            return Ok(Self(picture));
        }
        let picture = Arc::new(Inner::read(source)?);
        if cfg!(debug_assertions) && !picture.skipped.is_empty() {
            let skipped: Vec<_> = picture.skipped.iter().map(ToString::to_string).collect();
            tracing::warn!(
                title = picture.title.as_deref(),
                "an SVG picture is drawn without {}",
                skipped.join(", ")
            );
        }
        lock(&IN_USE).add(hash, &picture);
        Ok(Self(picture))
    }

    /// [`Self::parse`] for the bytes of a file.
    ///
    /// # Errors
    ///
    /// As [`Self::parse`], and when the bytes are not UTF-8 text.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SvgError> {
        if bytes.starts_with(&[0x1f, 0x8b]) {
            return Err(SvgError::Compressed);
        }
        Self::parse(std::str::from_utf8(bytes).map_err(|_| SvgError::NotText)?)
    }

    /// The size the file asks for with `width`, `height` and `viewBox`, in
    /// logical pixels.
    #[must_use]
    pub fn size(&self) -> Size {
        self.0.size
    }

    /// The text of the file's `<title>`, which describes the picture.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.0.title.as_deref()
    }

    /// What the file uses that isn't drawn, each with the first place, in
    /// the order of the file.
    #[must_use]
    pub fn skipped(&self) -> &[SkippedFeature] {
        &self.0.skipped
    }

    /// Whether [`SvgColors::current`] changes the picture.
    #[must_use]
    pub fn uses_current_color(&self) -> bool {
        self.0.uses_current_color
    }

    /// Commands that draw the picture from the origin, `scale` times its
    /// [size](Self::size).
    ///
    /// Curves are prepared for this scale. Replay the commands under a
    /// transform that shrinks them and they stay sharp; draw again to
    /// enlarge them. The latest few drawings are kept, so asking again for
    /// one of them costs nothing.
    #[must_use]
    pub fn draw(&self, scale: f32, colors: SvgColors) -> DisplayList {
        if !(scale.is_finite() && scale > 0.) {
            return DisplayList::new();
        }
        let colors = SvgColors {
            current: if self.0.uses_current_color {
                colors.current
            } else {
                SvgColors::default().current
            },
            ..colors
        };
        let key = (scale.to_bits(), colors);
        {
            let mut drawings = lock(&self.0.drawings);
            if let Some(at) = drawings.iter().position(|(of, _)| *of == key) {
                let kept = drawings.remove(at);
                let drawing = kept.1.clone();
                drawings.push(kept);
                return drawing;
            }
        }
        let tree = Tree::parse(&self.0.source).expect("the text was read before");
        let drawing = draw(&tree, f64::from(scale), colors).commands;
        let mut drawings = lock(&self.0.drawings);
        if drawings.len() == KEPT_DRAWINGS {
            drawings.remove(0);
        }
        drawings.push((key, drawing.clone()));
        drawing
    }
}

impl PartialEq for SvgPicture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.source == other.0.source
    }
}

impl Eq for SvgPicture {}

impl fmt::Debug for SvgPicture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SvgPicture")
            .field("size", &self.0.size)
            .field("title", &self.0.title)
            .field("skipped", &self.0.skipped)
            .finish_non_exhaustive()
    }
}

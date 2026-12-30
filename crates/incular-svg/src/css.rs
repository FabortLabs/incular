//! Style sheets, and the declarations that apply to one element.

use crate::xml::{ElementId, Tree};

/// Declares the properties the reader knows, with their CSS names.
macro_rules! properties {
    ($($variant:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Property { $($variant),* }

        impl Property {
            const COUNT: usize = [$($name),*].len();

            fn named(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

properties! {
    ClipPath = "clip-path",
    ClipRule = "clip-rule",
    Color = "color",
    Display = "display",
    Fill = "fill",
    FillOpacity = "fill-opacity",
    FillRule = "fill-rule",
    Filter = "filter",
    FontSize = "font-size",
    Isolation = "isolation",
    MarkerEnd = "marker-end",
    MarkerMid = "marker-mid",
    MarkerStart = "marker-start",
    Mask = "mask",
    MaskType = "mask-type",
    MixBlendMode = "mix-blend-mode",
    Opacity = "opacity",
    Overflow = "overflow",
    PaintOrder = "paint-order",
    StopColor = "stop-color",
    StopOpacity = "stop-opacity",
    Stroke = "stroke",
    StrokeDasharray = "stroke-dasharray",
    StrokeDashoffset = "stroke-dashoffset",
    StrokeLinecap = "stroke-linecap",
    StrokeLinejoin = "stroke-linejoin",
    StrokeMiterlimit = "stroke-miterlimit",
    StrokeOpacity = "stroke-opacity",
    StrokeWidth = "stroke-width",
    Transform = "transform",
    VectorEffect = "vector-effect",
    Visibility = "visibility",
}

/// Rank of a `style` attribute among selectors.
const INLINE: u32 = 1 << 30;
const IMPORTANT: u32 = 1 << 31;
/// More rules than this are ignored, since each is tried on each element.
const MAX_RULES: usize = 4096;

/// The winning declaration of each property for one element.
pub(crate) struct Declarations<'t> {
    values: [Option<(u32, &'t str)>; Property::COUNT],
}

impl<'t> Declarations<'t> {
    pub(crate) fn of(tree: &'t Tree<'_>, id: ElementId, sheet: &StyleSheet<'t>) -> Self {
        let mut result = Self {
            values: [None; Property::COUNT],
        };
        let mut inline = None;
        for (name, value) in tree.attributes(id) {
            if name == "style" {
                inline = Some(value);
            } else if let Some(property) = Property::named(name) {
                result.set(property, value, 0);
            }
        }
        for rule in &sheet.rules {
            if rule.selector.matches(tree, id) {
                for &(property, value, rank) in &sheet.declarations[rule.declarations.clone()] {
                    result.set(property, value, rank | rule.selector.rank);
                }
            }
        }
        for (property, value, rank) in declarations(inline.unwrap_or_default()) {
            result.set(property, value, rank | INLINE);
        }
        result
    }

    fn set(&mut self, property: Property, value: &'t str, rank: u32) {
        let slot = &mut self.values[property as usize];
        if slot.is_none_or(|(before, _)| rank >= before) {
            *slot = Some((rank, value.trim()));
        }
    }

    pub(crate) fn get(&self, property: Property) -> Option<&'t str> {
        self.values[property as usize].map(|(_, value)| value)
    }
}

/// The declarations of a block, each with [`IMPORTANT`] or zero.
fn declarations(block: &str) -> impl Iterator<Item = (Property, &str, u32)> {
    block.split(';').filter_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        let property = Property::named(name.trim())?;
        Some(match value.trim_end().strip_suffix("!important") {
            Some(value) => (property, value, IMPORTANT),
            None => (property, value, 0),
        })
    })
}

/// The rules of every `<style>` in a file.
#[derive(Default)]
pub(crate) struct StyleSheet<'t> {
    rules: Vec<Rule<'t>>,
    declarations: Vec<(Property, &'t str, u32)>,
    /// Whether some rules use CSS that isn't read.
    pub(crate) incomplete: bool,
}

struct Rule<'t> {
    selector: Selector<'t>,
    declarations: std::ops::Range<usize>,
}

impl<'t> StyleSheet<'t> {
    /// Reads `text`, whose comments [`without_comments`] took out.
    pub(crate) fn add(&mut self, mut text: &'t str) {
        while let Some(open) = text.find('{') {
            let mut prelude = &text[..open];
            // `@import` and `@charset` end without a block.
            if let Some(end) = prelude.rfind(';') {
                self.incomplete |= prelude.contains("@import");
                prelude = &prelude[end + 1..];
            }
            let body = &text[open + 1..];
            let end = block_end(body);
            text = body.get(end + 1..).unwrap_or_default();
            if prelude.trim_start().starts_with('@') {
                // Fonts only matter to text, which reports itself.
                self.incomplete |= !prelude.trim_start().starts_with("@font-face");
                continue;
            }
            let first = self.declarations.len();
            self.declarations.extend(declarations(&body[..end]));
            let range = first..self.declarations.len();
            if range.is_empty() {
                continue;
            }
            for selector in prelude.split(',') {
                match Selector::parse(selector) {
                    Some(selector) if self.rules.len() < MAX_RULES => self.rules.push(Rule {
                        selector,
                        declarations: range.clone(),
                    }),
                    _ => self.incomplete = true,
                }
            }
        }
    }
}

/// The end of a block whose `{` was taken, past any blocks inside it.
fn block_end(body: &str) -> usize {
    let mut depth = 0;
    for (at, byte) in body.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 0 => return at,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    body.len()
}

/// `text` without CSS comments.
pub(crate) fn without_comments(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, comment)) = rest.split_once("/*") {
        result.push_str(before);
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    result.push_str(rest);
    result
}

/// `g.icon > .line`: compound selectors, the subject last.
struct Selector<'t> {
    parts: Vec<Compound<'t>>,
    rank: u32,
}

#[derive(Default)]
struct Compound<'t> {
    tag: Option<&'t str>,
    id: Option<&'t str>,
    classes: Vec<&'t str>,
    /// Whether the part before this one must be the parent (`>`), not just
    /// any ancestor.
    child: bool,
}

impl<'t> Selector<'t> {
    fn parse(text: &'t str) -> Option<Self> {
        let mut parts = Vec::new();
        let mut child = false;
        let (mut ids, mut classes, mut tags) = (0_u32, 0_u32, 0_u32);
        let mut rest = text.trim();
        while !rest.is_empty() {
            let mut part = Compound {
                child: std::mem::take(&mut child),
                ..Compound::default()
            };
            let mut named = false;
            loop {
                let (kind, name) = match rest.as_bytes().first() {
                    Some(kind @ (b'.' | b'#')) => (*kind, &rest[1..]),
                    Some(b'*') if !named => {
                        rest = &rest[1..];
                        named = true;
                        continue;
                    }
                    _ if named => break,
                    _ => (b' ', rest),
                };
                let end = name
                    .bytes()
                    .position(|byte| {
                        !(byte.is_ascii_alphanumeric() || b"-_".contains(&byte) || byte >= 128)
                    })
                    .unwrap_or(name.len());
                if end == 0 {
                    return None;
                }
                let (name, after) = name.split_at(end);
                rest = after;
                named = true;
                match kind {
                    b'.' => {
                        part.classes.push(name);
                        classes += 1;
                    }
                    b'#' => {
                        part.id = Some(name);
                        ids += 1;
                    }
                    _ => {
                        part.tag = Some(name);
                        tags += 1;
                    }
                }
            }
            parts.push(part);
            let after = rest.trim_start();
            if let Some(after) = after.strip_prefix('>') {
                child = true;
                rest = after.trim_start();
                if rest.is_empty() {
                    return None;
                }
            } else if after.len() == rest.len() && !rest.is_empty() {
                // `:hover`, `[attribute]` and the like.
                return None;
            } else {
                rest = after;
            }
        }
        // Presentation attributes rank below every selector.
        let rank = (ids.min(63) << 20 | classes.min(1023) << 10 | tags.min(1023)) + 1;
        (!parts.is_empty()).then_some(Self { parts, rank })
    }

    fn matches(&self, tree: &Tree<'_>, id: ElementId) -> bool {
        let Some((subject, ancestors)) = self.parts.split_last() else {
            return false;
        };
        if !subject.matches(tree, id) {
            return false;
        }
        let mut must_be_parent = subject.child;
        let mut at = tree.element(id).parent;
        for part in ancestors.iter().rev() {
            loop {
                let Some(ancestor) = at else {
                    return false;
                };
                at = tree.element(ancestor).parent;
                if part.matches(tree, ancestor) {
                    break;
                }
                if must_be_parent {
                    return false;
                }
            }
            must_be_parent = part.child;
        }
        true
    }
}

impl Compound<'_> {
    fn matches(&self, tree: &Tree<'_>, id: ElementId) -> bool {
        self.tag.is_none_or(|tag| tree.element(id).name == tag)
            && self
                .id
                .is_none_or(|wanted| tree.attribute(id, "id") == Some(wanted))
            && (self.classes.is_empty() || {
                let classes = tree.attribute(id, "class").unwrap_or_default();
                self.classes.iter().all(|wanted| {
                    classes
                        .split_ascii_whitespace()
                        .any(|class| class == *wanted)
                })
            })
    }
}

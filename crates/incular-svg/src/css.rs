//! Style sheets, and the declarations that apply to one element.

use std::collections::HashMap;

use crate::{
    style::{Paint, plain, rule},
    values::{Axis, Viewport, length, lengths, origin, share, transform, url},
    work::{self, Work},
    xml::{ElementId, Tree},
};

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
    TransformBox = "transform-box",
    TransformOrigin = "transform-origin",
    VectorEffect = "vector-effect",
    Visibility = "visibility",
    // Neither is a name in CSS; see `Property::in_css`.
    Geometry = "",
    Custom = "--",
}

impl Property {
    /// The property `name` in a style, where the size and place of a shape
    /// can stand too. Those are read from attributes only.
    fn in_css(name: &str) -> Option<Self> {
        match name {
            "cx" | "cy" | "d" | "height" | "r" | "rx" | "ry" | "width" | "x" | "y" => {
                Some(Self::Geometry)
            }
            _ if name.starts_with("--") => Some(Self::Custom),
            _ => Self::named(name),
        }
    }

    /// Whether `value` can be read. CSS drops a declaration that can't, so
    /// that the one before it holds: files give a color that every program
    /// reads, and then the same one in a newer notation.
    fn accepts(self, value: &str) -> bool {
        matches!(value, "inherit" | "unset")
            || match self {
                Self::Fill | Self::Stroke => Paint::read(value).is_some(),
                Self::Color | Self::StopColor => plain(value).is_some(),
                Self::FillOpacity | Self::Opacity | Self::StopOpacity | Self::StrokeOpacity => {
                    share(value).is_some()
                }
                Self::ClipPath | Self::Mask => value == "none" || url(value).is_some(),
                Self::Transform => transform(value).is_some(),
                Self::TransformOrigin => origin(value, Viewport::UNIT, 0.).is_some(),
                Self::FillRule | Self::ClipRule => rule(value).is_some(),
                Self::StrokeWidth | Self::StrokeDashoffset => {
                    length(value, Axis::Diagonal, Viewport::UNIT, 0.).is_some()
                }
                Self::StrokeDasharray => {
                    value == "none" || lengths(value, Viewport::UNIT, 0.).is_some()
                }
                Self::StrokeMiterlimit => value.parse::<f32>().is_ok(),
                _ => true,
            }
    }
}

/// Rank of a `style` attribute among selectors.
const INLINE: u32 = 1 << 30;
const IMPORTANT: u32 = 1 << 31;
/// More rules than this are ignored.
const MAX_RULES: usize = 4096;

/// The winning declaration of each property for one element.
pub(crate) struct Declarations<'t> {
    values: [Option<(u32, &'t str)>; Property::COUNT],
    /// Whether the element has a value that can't be read.
    pub(crate) has_unread: bool,
}

impl<'t> Declarations<'t> {
    /// The part that `work` is enough for.
    pub(crate) fn of(
        tree: &'t Tree<'_>,
        id: ElementId,
        sheet: &StyleSheet<'t>,
        work: &Work,
    ) -> Self {
        let mut result = Self {
            values: [None; Property::COUNT],
            has_unread: false,
        };
        // Everything about the element is read anew each time but the
        // outline of a path.
        if !work.take(work::ELEMENT + tree.weight(id)) {
            return result;
        }
        let mut inline = None;
        for (name, value) in tree.attributes(id) {
            if name == "style" {
                inline = Some(value);
            } else if let Some(property) = Property::named(name) {
                result.set(property, value, 0);
            }
        }
        for at in sheet.candidates(tree, id, work) {
            let rule = &sheet.rules[at];
            if work.is_used_up() {
                break;
            }
            if rule.selector.matches(tree, id, work) {
                for &(property, value, rank) in &sheet.declarations[rule.declarations.clone()] {
                    if !work.take(work::DECLARATION + 3 * value.len()) {
                        break;
                    }
                    result.set(property, value, rank | rule.selector.rank);
                }
            }
        }
        for (property, value, rank) in declarations(inline.unwrap_or_default()) {
            result.set(property, value, rank | INLINE);
        }
        let geometry = result.get(Property::Geometry).is_some() && tree.element(id).name != "svg";
        result.has_unread |= geometry || result.get(Property::Custom).is_some();
        result
    }

    fn set(&mut self, property: Property, value: &'t str, rank: u32) {
        let value = value.trim();
        if !property.accepts(value) {
            self.has_unread = true;
            return;
        }
        let slot = &mut self.values[property as usize];
        if slot.is_none_or(|(before, _)| rank >= before) {
            *slot = Some((rank, value));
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
        let property = Property::in_css(name.trim())?;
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
    /// The rules by a name that their last part asks for, so that only the
    /// ones that may match are tried.
    by_name: HashMap<Name<'t>, Vec<usize>>,
    declarations: Vec<(Property, &'t str, u32)>,
    /// Whether some rules use CSS that isn't read.
    pub(crate) incomplete: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Name<'t> {
    Id(&'t str),
    Class(&'t str),
    Tag(&'t str),
    Any,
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
                    Some(selector) if self.rules.len() < MAX_RULES => {
                        let rules = self.by_name.entry(selector.subject()).or_default();
                        rules.push(self.rules.len());
                        self.rules.push(Rule {
                            selector,
                            declarations: range.clone(),
                        });
                    }
                    _ => self.incomplete = true,
                }
            }
        }
    }
}

impl StyleSheet<'_> {
    /// The rules that may match an element, in their order.
    fn candidates(&self, tree: &Tree<'_>, id: ElementId, work: &Work) -> Vec<usize> {
        let mut found = Vec::new();
        if self.rules.is_empty() {
            return found;
        }
        let mut add = |name| {
            if let Some(rules) = self.by_name.get(&name)
                && work.take(rules.len())
            {
                found.extend_from_slice(rules);
            }
        };
        add(Name::Any);
        add(Name::Tag(tree.element(id).name));
        if let Some(name) = tree.attribute(id, "id") {
            add(Name::Id(name));
        }
        let classes = tree.attribute(id, "class").unwrap_or_default();
        for class in classes.split_ascii_whitespace() {
            add(Name::Class(class));
        }
        found.sort_unstable();
        // An element can have a class twice.
        found.dedup();
        found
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
    /// What to look the selector up by.
    fn subject(&self) -> Name<'t> {
        let Some(subject) = self.parts.last() else {
            return Name::Any;
        };
        let id = subject.id.map(Name::Id);
        id.or_else(|| subject.classes.first().copied().map(Name::Class))
            .or_else(|| subject.tag.map(Name::Tag))
            .unwrap_or(Name::Any)
    }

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

    fn matches(&self, tree: &Tree<'_>, id: ElementId, work: &Work) -> bool {
        let Some((subject, ancestors)) = self.parts.split_last() else {
            return false;
        };
        if !subject.matches(tree, id, work) {
            return false;
        }
        let parent = |of: ElementId| tree.element(of).parent;
        let mut must_be_parent = subject.child;
        let mut at = parent(id);
        let mut next = ancestors.len();
        // Where to go on when a parent doesn't match: the ancestor above the
        // one that the last space found, which may have been the wrong one.
        let mut retry = None;
        while next > 0 {
            let Some(ancestor) = at else {
                return false;
            };
            let part = &ancestors[next - 1];
            let found = part.matches(tree, ancestor, work);
            at = parent(ancestor);
            if found {
                if !must_be_parent {
                    retry = Some((next, at));
                }
                must_be_parent = part.child;
                next -= 1;
            } else if must_be_parent {
                let Some((again, above)) = retry else {
                    return false;
                };
                (next, at, must_be_parent) = (again, above, false);
            }
        }
        true
    }
}

impl Compound<'_> {
    fn matches(&self, tree: &Tree<'_>, id: ElementId, work: &Work) -> bool {
        let wanted = self.tag.map_or(0, str::len) + self.id.map_or(0, str::len);
        if !work.take(1 + wanted) || self.tag.is_some_and(|tag| tree.element(id).name != tag) {
            return false;
        }
        if self.id.is_none() && self.classes.is_empty() {
            return true;
        }
        let classes = tree.attribute(id, "class").unwrap_or_default();
        work.take(tree.attributes(id).len() + classes.len() * self.classes.len())
            && self
                .id
                .is_none_or(|wanted| tree.attribute(id, "id") == Some(wanted))
            && self.classes.iter().all(|wanted| {
                classes
                    .split_ascii_whitespace()
                    .any(|class| class == *wanted)
            })
    }
}

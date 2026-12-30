//! The part of XML that SVG files use, read into a flat tree.
//!
//! Files are untrusted: nesting and size are bounded, entities a file
//! declares itself are dropped instead of expanded, and nothing is loaded.

use std::borrow::Cow;

use crate::SvgError;

/// Longest text read.
const MAX_BYTES: usize = 16 << 20;
/// Deepest nesting read; drawing recurses this far.
pub(crate) const MAX_DEPTH: usize = 128;
const MAX_ELEMENTS: usize = 100_000;

/// Names a file may give the SVG namespace. One is usual.
const MAX_PREFIXES: usize = 16;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// Index of an [`Element`] in its [`Tree`].
pub(crate) type ElementId = usize;

pub(crate) struct Element<'a> {
    /// The name without its prefix; empty for elements that aren't SVG.
    pub(crate) name: &'a str,
    pub(crate) line: u32,
    pub(crate) parent: Option<ElementId>,
    first_child: Option<ElementId>,
    last_child: Option<ElementId>,
    next_sibling: Option<ElementId>,
    attributes: std::ops::Range<usize>,
    /// See [`Tree::weight`].
    weight: usize,
    /// Kept for `style` and `title` only.
    pub(crate) text: Cow<'a, str>,
}

/// The elements of a file in document order; the root is the first.
pub(crate) struct Tree<'a> {
    elements: Vec<Element<'a>>,
    attributes: Vec<(&'a str, Cow<'a, str>)>,
}

impl<'a> Tree<'a> {
    pub(crate) const ROOT: ElementId = 0;

    pub(crate) fn element(&self, id: ElementId) -> &Element<'a> {
        &self.elements[id]
    }

    pub(crate) fn elements(&self) -> impl Iterator<Item = (ElementId, &Element<'a>)> {
        self.elements.iter().enumerate()
    }

    pub(crate) fn children(&self, id: ElementId) -> impl Iterator<Item = ElementId> + '_ {
        std::iter::successors(self.elements[id].first_child, |&child| {
            self.elements[child].next_sibling
        })
    }

    pub(crate) fn attributes(
        &self,
        id: ElementId,
    ) -> impl ExactSizeIterator<Item = (&'a str, &str)> {
        self.attributes[self.elements[id].attributes.clone()]
            .iter()
            .map(|(name, value)| (*name, value.as_ref()))
    }

    pub(crate) fn attribute(&self, id: ElementId, name: &str) -> Option<&str> {
        self.attributes(id)
            .find_map(|(found, value)| (found == name).then_some(value))
    }

    /// What reading the attributes of an element costs, for [`Work`]. The
    /// data of a path isn't counted, since it is read once.
    ///
    /// [`Work`]: crate::work::Work
    pub(crate) fn weight(&self, id: ElementId) -> usize {
        self.elements[id].weight
    }

    /// `href`, or `xlink:href` as older files write it.
    pub(crate) fn href(&self, id: ElementId) -> Option<&str> {
        self.attribute(id, "href").or_else(|| {
            self.attributes(id)
                .find_map(|(name, value)| name.ends_with(":href").then_some(value))
        })
    }

    pub(crate) fn parse(text: &'a str) -> Result<Self, SvgError> {
        if text.len() > MAX_BYTES {
            return Err(SvgError::TooLarge { limit: "16 MiB" });
        }
        let mut parser = Parser {
            text,
            at: 0,
            open: Vec::new(),
            prefixes: vec!["svg"],
            tree: Self {
                elements: Vec::new(),
                attributes: Vec::new(),
            },
        };
        match parser.document() {
            Ok(()) => Ok(parser.tree),
            Err(problem) => Err(problem.at_line(line_of(text, parser.at))),
        }
    }
}

enum Problem {
    Syntax(&'static str),
    TooDeep,
    Other(SvgError),
}

impl Problem {
    fn at_line(self, line: u32) -> SvgError {
        match self {
            Self::Syntax(problem) => SvgError::Syntax { line, problem },
            Self::TooDeep => SvgError::TooDeep { line },
            Self::Other(error) => error,
        }
    }
}

fn line_of(text: &str, at: usize) -> u32 {
    let lines = text.as_bytes()[..at.min(text.len())]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count();
    u32::try_from(lines + 1).unwrap_or(u32::MAX)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    /// The elements that are open, with their full names.
    open: Vec<(ElementId, &'a str)>,
    /// Prefixes bound to the SVG namespace anywhere so far.
    prefixes: Vec<&'a str>,
    tree: Tree<'a>,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn take(&mut self, expected: &str) -> bool {
        let found = self.rest().starts_with(expected);
        self.at += if found { expected.len() } else { 0 };
        found
    }

    /// Takes the text before `end`, and `end` itself.
    fn until(&mut self, end: &str, problem: &'static str) -> Result<&'a str, Problem> {
        let rest = self.rest();
        let length = rest.find(end).ok_or(Problem::Syntax(problem))?;
        self.at += length + end.len();
        Ok(&rest[..length])
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        let spaces = rest.bytes().position(|byte| !byte.is_ascii_whitespace());
        self.at += spaces.unwrap_or(rest.len());
    }

    fn name(&mut self) -> Result<&'a str, Problem> {
        let rest = self.rest();
        let end = rest
            .bytes()
            .position(|byte| byte.is_ascii_whitespace() || b"/>=<\"'".contains(&byte))
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(Problem::Syntax("expected a name"));
        }
        self.at += end;
        Ok(&rest[..end])
    }

    fn document(&mut self) -> Result<(), Problem> {
        self.take("\u{feff}");
        // Counted along the way, since counting from the start for every
        // element takes quadratic time.
        let mut line = 1;
        let mut counted = 0;
        while self.at < self.text.len() {
            let text = self.rest();
            let text = &text[..text.find('<').unwrap_or(text.len())];
            self.at += text.len();
            if !text.trim().is_empty() {
                self.characters(unescape(text))?;
            }
            if self.at == self.text.len() {
                break;
            }
            if self.take("<!--") {
                self.until("-->", "a comment is not closed")?;
            } else if self.take("<![CDATA[") {
                let text = self.until("]]>", "a CDATA section is not closed")?;
                self.characters(Cow::Borrowed(text))?;
            } else if self.take("<?") {
                self.until("?>", "a processing instruction is not closed")?;
            } else if self.take("<!") {
                self.document_type()?;
            } else if self.take("</") {
                let name = self.name()?;
                self.skip_spaces();
                if !self.take(">") {
                    return Err(Problem::Syntax("expected `>`"));
                }
                if self.open.pop().is_none_or(|(_, open)| open != name) {
                    return Err(Problem::Syntax("a closing tag has no matching opening tag"));
                }
            } else {
                self.at += 1;
                let passed = &self.text.as_bytes()[counted..self.at];
                line += passed.iter().filter(|byte| **byte == b'\n').count();
                counted = self.at;
                self.element(u32::try_from(line).unwrap_or(u32::MAX))?;
            }
        }
        if !self.open.is_empty() {
            return Err(Problem::Syntax("an element is not closed"));
        }
        if self.tree.elements.is_empty() {
            return Err(Problem::Syntax("the file has no elements"));
        }
        Ok(())
    }

    fn characters(&mut self, text: Cow<'a, str>) -> Result<(), Problem> {
        let Some(&(id, _)) = self.open.last() else {
            return Err(Problem::Syntax("expected an `<svg>` element"));
        };
        let element = &mut self.tree.elements[id];
        if matches!(element.name, "style" | "title") {
            if element.text.is_empty() {
                element.text = text;
            } else {
                element.text.to_mut().push_str(&text);
            }
        }
        Ok(())
    }

    /// Skips the rest of `<!DOCTYPE …>` with the declarations inside it.
    fn document_type(&mut self) -> Result<(), Problem> {
        const OPEN: &str = "a document type is not closed";
        let mut inside = false;
        loop {
            let rest = self.rest();
            let next = rest
                .find(['"', '\'', '[', ']', '>', '<'])
                .ok_or(Problem::Syntax(OPEN))?;
            self.at += next + 1;
            match rest.as_bytes()[next] {
                b'[' => inside = true,
                b']' => inside = false,
                b'>' if !inside => return Ok(()),
                b'<' if self.take("!--") => {
                    self.until("-->", OPEN)?;
                }
                b'"' => {
                    self.until("\"", OPEN)?;
                }
                b'\'' => {
                    self.until("'", OPEN)?;
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, line: u32) -> Result<(), Problem> {
        let id = self.tree.elements.len();
        let parent = self.open.last().map(|(parent, _)| *parent);
        if parent.is_none() && id != 0 {
            return Err(Problem::Syntax("there is more than one outermost element"));
        }
        if id == MAX_ELEMENTS {
            let limit = "100,000 elements";
            return Err(Problem::Other(SvgError::TooLarge { limit }));
        }
        let full_name = self.name()?;
        let first = self.tree.attributes.len();
        let closed = loop {
            self.skip_spaces();
            if self.take("/>") {
                break true;
            }
            if self.take(">") {
                break false;
            }
            let name = self.name()?;
            self.skip_spaces();
            if !self.take("=") {
                return Err(Problem::Syntax("an attribute has no value"));
            }
            self.skip_spaces();
            const QUOTES: &str = "an attribute's value is not in quotes";
            let quote = match self.rest().as_bytes().first() {
                Some(b'"') => "\"",
                Some(b'\'') => "'",
                _ => return Err(Problem::Syntax(QUOTES)),
            };
            self.at += 1;
            let value = unescape(self.until(quote, QUOTES)?);
            if value == SVG_NAMESPACE
                && let Some(prefix) = name.strip_prefix("xmlns:")
                && self.prefixes.len() < MAX_PREFIXES
                && !self.prefixes.contains(&prefix)
            {
                self.prefixes.push(prefix);
            }
            self.tree.attributes.push((name, value));
        };
        let name = match full_name.split_once(':') {
            Some((prefix, name)) if self.prefixes.contains(&prefix) => name,
            Some(_) => "",
            None => full_name,
        };
        if parent.is_none() && name != "svg" {
            return Err(Problem::Other(SvgError::NotSvg {
                root: full_name.chars().take(64).collect(),
            }));
        }
        let weigh = |(name, value): &(&str, Cow<'_, str>)| {
            let is_outline = *name == "d";
            // Numbers are read more than once: to see where they end, and
            // whether the whole value can be read.
            4 + if is_outline { 0 } else { value.len() * 3 }
        };
        let weight = self.tree.attributes[first..].iter().map(weigh).sum();
        self.tree.elements.push(Element {
            name,
            line,
            parent,
            first_child: None,
            last_child: None,
            next_sibling: None,
            attributes: first..self.tree.attributes.len(),
            weight,
            text: Cow::Borrowed(""),
        });
        if let Some(parent) = parent {
            let previous = self.tree.elements[parent].last_child.replace(id);
            match previous {
                Some(previous) => self.tree.elements[previous].next_sibling = Some(id),
                None => self.tree.elements[parent].first_child = Some(id),
            }
        }
        if !closed {
            if self.open.len() == MAX_DEPTH {
                return Err(Problem::TooDeep);
            }
            self.open.push((id, full_name));
        }
        Ok(())
    }
}

/// Replaces character references. An entity that XML doesn't define itself
/// is dropped: expanding what a file declares lets a small file grow without
/// end, and design tools use them for namespace names only.
fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        result.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let Some(end) = rest.bytes().take(64).position(|byte| byte == b';') else {
            result.push('&');
            continue;
        };
        let name = &rest[..end];
        rest = &rest[end + 1..];
        let character = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix('#').and_then(|number| {
                let code = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                code.ok().and_then(char::from_u32)
            }),
        };
        result.extend(character);
    }
    result.push_str(rest);
    Cow::Owned(result)
}

//! From Markdown to [`Block`]s, with `pulldown-cmark` as the parser.

use std::{ops::Range, rc::Rc, sync::Arc};

use pulldown_cmark::{
    Alignment, BrokenLink, CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use url::Url;

use crate::{Block, CellAlignment, Inline, List, ListItem, Table};

/// Link labels compare without case and with any white space.
pub(crate) fn label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A `[label]: address` line.
pub(crate) struct Definition {
    pub(crate) label: String,
    pub(crate) address: String,
    pub(crate) range: Range<usize>,
}

#[derive(Default)]
pub(crate) struct Parsed {
    /// Each block with the byte where it starts.
    pub(crate) blocks: Vec<(Block, usize)>,
    pub(crate) definitions: Vec<Definition>,
    /// Labels in brackets that nothing defined, and where they are.
    pub(crate) missing: Vec<(String, usize)>,
}

/// Parses `source`. `defined` knows the addresses of labels outside of it.
pub(crate) fn parse(source: &str, defined: impl Fn(&str) -> Option<String>) -> Parsed {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut missing = Vec::new();
    let mut resolve = |link: BrokenLink<'_>| {
        let label = label(&link.reference);
        if let Some(address) = defined(&label) {
            return Some((CowStr::from(address), CowStr::from("")));
        }
        missing.push((label, link.span.start));
        None
    };
    let parser = Parser::new_with_broken_link_callback(source, options, Some(&mut resolve));
    let definitions = parser
        .reference_definitions()
        .iter()
        .map(|(name, definition)| Definition {
            label: label(name),
            address: definition.dest.to_string(),
            range: definition.span.clone(),
        })
        .collect();
    let mut builder = Builder::default();
    for (event, range) in parser.into_offset_iter() {
        builder.event(event, range.start);
    }
    Parsed {
        blocks: builder.blocks,
        definitions,
        missing,
    }
}

/// A block or item that is still open.
enum Open {
    Text(Option<u8>),
    Code(String),
    Quote(Vec<Rc<Block>>),
    List(List),
    Item(ListItem),
    Table(Table),
}

#[derive(Default)]
struct Builder {
    blocks: Vec<(Block, usize)>,
    /// Where the open top-level block starts.
    start: usize,
    open: Vec<Open>,
    inlines: Vec<Inline>,
    strong: usize,
    emphasis: usize,
    struck: usize,
    /// The addresses of the open links and images.
    links: Vec<Option<Arc<str>>>,
}

impl Builder {
    fn event(&mut self, event: Event<'_>, start: usize) {
        if self.open.is_empty() && self.inlines.is_empty() {
            self.start = start;
        }
        match event {
            Event::Start(tag) => self.open_tag(tag),
            Event::End(tag) => self.close_tag(tag),
            Event::Text(text) => match (self.open.last(), self.inlines.first_mut()) {
                (Some(Open::Code(_)), Some(code)) => code.text.push_str(&text),
                (Some(Open::Code(_)), None) => self.inlines.push(Inline {
                    text: text.into_string(),
                    ..Inline::default()
                }),
                _ => self.text(&text, false),
            },
            Event::Code(text) => self.text(&text, true),
            Event::Html(text)
            | Event::InlineHtml(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text)
            | Event::FootnoteReference(text) => self.text(&text, false),
            Event::SoftBreak => self.text(" ", false),
            Event::HardBreak => self.text("\n", false),
            Event::Rule => self.finish(Block::Rule),
            Event::TaskListMarker(checked) => {
                if let Some(Open::Item(item)) = self
                    .open
                    .iter_mut()
                    .rev()
                    .find(|open| matches!(open, Open::Item(_)))
                {
                    item.checked = Some(checked);
                }
            }
        }
    }

    fn open_tag(&mut self, tag: Tag<'_>) {
        // The text of a tight item has no paragraph of its own.
        if matches!(tag, Tag::List(_) | Tag::BlockQuote(_) | Tag::CodeBlock(_)) {
            self.close_tight_text();
        }
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => self.open.push(Open::Text(None)),
            Tag::Heading { level, .. } => self.open.push(Open::Text(Some(number(level)))),
            Tag::BlockQuote(_) => self.open.push(Open::Quote(Vec::new())),
            Tag::CodeBlock(kind) => self.open.push(Open::Code(match kind {
                CodeBlockKind::Fenced(info) => {
                    info.split([' ', ',']).next().unwrap_or_default().to_owned()
                }
                CodeBlockKind::Indented => String::new(),
            })),
            Tag::List(start) => self.open.push(Open::List(List {
                start,
                is_tight: true,
                items: Vec::new(),
            })),
            Tag::Item => self.open.push(Open::Item(ListItem::default())),
            Tag::Table(alignments) => self.open.push(Open::Table(Table {
                alignments: alignments.into_iter().map(alignment).collect(),
                ..Table::default()
            })),
            Tag::TableRow => {
                if let Some(Open::Table(table)) = self.open.last_mut() {
                    table.rows.push(Vec::new());
                }
            }
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strong => self.strong += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.links.push(safe_address(&dest_url));
            }
            // Extensions that are off.
            _ => {}
        }
    }

    fn close_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.emphasis -= 1,
            TagEnd::Strong => self.strong -= 1,
            TagEnd::Strikethrough => self.struck -= 1,
            TagEnd::Link | TagEnd::Image => drop(self.links.pop()),
            TagEnd::TableCell => {
                let cell = self.take_inlines();
                if let Some(Open::Table(table)) = self.open.last_mut() {
                    match table.rows.last_mut() {
                        Some(row) => row.push(cell),
                        None => table.header.push(cell),
                    }
                }
            }
            TagEnd::Paragraph
            | TagEnd::HtmlBlock
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::Table => self.close_block(),
            _ => {}
        }
    }

    fn close_block(&mut self) {
        if matches!(self.open.last(), Some(Open::Item(_))) {
            self.close_tight_text();
        }
        let Some(open) = self.open.pop() else {
            return;
        };
        let block = match open {
            Open::Text(level) => {
                // An item with a paragraph makes its list loose.
                if level.is_none()
                    && let [.., Open::List(list), Open::Item(_)] = self.open.as_mut_slice()
                {
                    list.is_tight = false;
                }
                let text = self.take_inlines();
                match level {
                    Some(level) => Block::Heading { level, text },
                    None => Block::Paragraph(text),
                }
            }
            Open::Code(language) => {
                let mut text = self.inlines.pop().unwrap_or_default().text;
                if text.ends_with('\n') {
                    text.pop();
                }
                Block::Code { language, text }
            }
            Open::Quote(blocks) => Block::Quote(blocks),
            Open::List(list) => Block::List(list),
            Open::Table(mut table) => {
                let columns = table.alignments.len();
                for row in &mut table.rows {
                    row.resize(columns, Vec::new());
                }
                Block::Table(table)
            }
            Open::Item(item) => {
                if let Some(Open::List(list)) = self.open.last_mut() {
                    list.items.push(Rc::new(item));
                }
                return;
            }
        };
        self.finish(block);
    }

    fn close_tight_text(&mut self) {
        if matches!(self.open.last(), Some(Open::Item(_))) && !self.inlines.is_empty() {
            let text = self.take_inlines();
            self.finish(Block::Paragraph(text));
        }
    }

    fn finish(&mut self, block: Block) {
        match self.open.last_mut() {
            Some(Open::Quote(blocks)) => blocks.push(Rc::new(block)),
            Some(Open::Item(item)) => item.blocks.push(Rc::new(block)),
            _ => self.blocks.push((block, self.start)),
        }
    }

    fn take_inlines(&mut self) -> Vec<Inline> {
        let mut inlines = std::mem::take(&mut self.inlines);
        // HTML blocks end with their line break.
        if let Some(last) = inlines.last_mut() {
            last.text.truncate(last.text.trim_end_matches('\n').len());
            if last.text.is_empty() {
                inlines.pop();
            }
        }
        // The parser splits text at every character that could be a marker, so
        // addresses are whole only here.
        if inlines.iter().any(|inline| bare_address(inline).is_some()) {
            inlines = inlines.into_iter().flat_map(link_addresses).collect();
        }
        inlines
    }

    fn text(&mut self, text: &str, is_code: bool) {
        if text.is_empty() {
            return;
        }
        let inline = Inline {
            text: String::new(),
            is_strong: self.strong > 0,
            is_emphasized: self.emphasis > 0,
            is_struck: self.struck > 0,
            is_code,
            link: self.links.iter().rev().find_map(Clone::clone),
        };
        match self.inlines.last_mut() {
            Some(last) if is_same_style(last, &inline) => last.text.push_str(text),
            _ => self.inlines.push(Inline {
                text: text.to_owned(),
                ..inline
            }),
        }
    }
}

fn is_same_style(a: &Inline, b: &Inline) -> bool {
    (
        a.is_strong,
        a.is_emphasized,
        a.is_struck,
        a.is_code,
        &a.link,
    ) == (
        b.is_strong,
        b.is_emphasized,
        b.is_struck,
        b.is_code,
        &b.link,
    )
}

const fn number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

const fn alignment(alignment: Alignment) -> CellAlignment {
    match alignment {
        Alignment::None => CellAlignment::Start,
        Alignment::Left => CellAlignment::Left,
        Alignment::Center => CellAlignment::Center,
        Alignment::Right => CellAlignment::Right,
    }
}

/// The address, if a click on it starts nothing but a browser or a mail app.
/// The URL parser drops what browsers ignore, such as a line break within
/// `javascript:`, so the scheme here is the one that would run.
fn safe_address(address: &str) -> Option<Arc<str>> {
    let url = Url::parse(address).ok()?;
    matches!(url.scheme(), "http" | "https" | "mailto").then(|| url.as_str().into())
}

/// Splits `inline` around the web addresses in its text.
fn link_addresses(mut inline: Inline) -> Vec<Inline> {
    let mut parts = Vec::new();
    while let Some(range) = bare_address(&inline) {
        let rest = inline.text.split_off(range.end);
        let address = inline.text.split_off(range.start);
        let link = safe_address(&address);
        let next = Inline {
            text: rest,
            ..inline.clone()
        };
        parts.push(inline);
        parts.push(Inline {
            text: address,
            link,
            ..next.clone()
        });
        inline = next;
    }
    parts.push(inline);
    parts.retain(|part| !part.text.is_empty());
    parts
}

/// The first `http://` or `https://` address in a text that is no link yet, by
/// the rules of GitHub's autolinks.
fn bare_address(inline: &Inline) -> Option<Range<usize>> {
    if inline.is_code || inline.link.is_some() {
        return None;
    }
    let text = inline.text.as_str();
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        let rest = &text[start..];
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|scheme| rest.starts_with(scheme));
        let begins_a_word = text[..start]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric());
        if let Some(scheme) = scheme
            && begins_a_word
        {
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
                .unwrap_or(rest.len());
            let address = without_punctuation(&rest[..end]);
            if address.len() > scheme.len() && safe_address(address).is_some() {
                return Some(start..start + address.len());
            }
        }
        from = start + "http".len();
    }
    None
}

/// Leaves out what ends the sentence rather than the address, and a closing
/// parenthesis that the address does not open.
fn without_punctuation(mut address: &str) -> &str {
    loop {
        let trimmed = address.trim_end_matches(['?', '!', '.', ',', ':', ';', '*', '_', '~', '\'']);
        let trimmed = match trimmed.strip_suffix(')') {
            Some(inner) if inner.matches(')').count() >= inner.matches('(').count() => inner,
            _ => trimmed,
        };
        if trimmed.len() == address.len() {
            return address;
        }
        address = trimmed;
    }
}

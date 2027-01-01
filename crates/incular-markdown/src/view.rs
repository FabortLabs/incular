//! From [`Block`]s to widgets.

use std::{
    any::TypeId,
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::{Rc, Weak},
    sync::Arc,
};

use incular_config::{Axis, CrossAxisAlignment, EdgeInsets, MainAxisSize};
use incular_core::Color;
use incular_text::{
    InlineSpan, TextAlign, TextDecoration, TextSpan, TextSpanGesture, TextSpanGestureKind,
    TextStyle,
};
use incular_widgets::{
    Border, BorderSide, BorderStyle, BoxDecoration, Builder, Column, Container, Expanded, Keep,
    Padding, Row, SelectableRegion, SelectionContainer, SelectionContainerDelegate, Semantics,
    SingleChildScrollView, SizedBox, Table, Text, Widget,
};

use crate::{Block, CellAlignment, Inline, List, MarkdownDocument, MarkdownStyle, document::Group};

/// How many lines of a code block are one paragraph. A block that grows lays
/// out its last paragraph again, not all of its lines.
const CODE_LINES: usize = 32;

type Wrap = dyn Fn(&Block, Widget) -> Widget;
type Follow = dyn Fn(&str);

/// Shows Markdown.
///
/// The text takes the [`DefaultTextStyle`](incular_widgets::DefaultTextStyle)
/// around it, and [`style`](Self::style) changes how the parts differ from it.
/// [`wrap`](Self::wrap) puts your own widgets around blocks, such as a
/// background behind code. People can select the text across blocks and copy it.
///
/// When the widget is built again with a text that begins with the previous
/// one, only the last block is parsed and built again. So an app can keep the
/// text of an answer in a signal and add to it.
#[derive(Clone)]
pub struct Markdown {
    content: Content,
    style: MarkdownStyle,
    is_selectable: bool,
    wrap: Option<(Rc<Wrap>, TypeId)>,
    follow: Option<Rc<Follow>>,
}

#[derive(Clone)]
enum Content {
    Text(Rc<str>),
    Document(MarkdownDocument),
}

impl fmt::Debug for Markdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Markdown")
            .field("style", &self.style)
            .field("is_selectable", &self.is_selectable)
            .finish_non_exhaustive()
    }
}

impl Markdown {
    /// Shows `text`.
    #[must_use]
    pub fn new(text: impl AsRef<str>) -> Self {
        Self::with(Content::Text(text.as_ref().into()))
    }

    /// Shows a document, and what is added to it later. A change rebuilds only
    /// this widget, not the component around it.
    #[must_use]
    pub fn document(document: &MarkdownDocument) -> Self {
        Self::with(Content::Document(document.clone()))
    }

    fn with(content: Content) -> Self {
        Self {
            content,
            style: MarkdownStyle::default(),
            is_selectable: true,
            wrap: None,
            follow: None,
        }
    }

    #[must_use]
    pub fn style(mut self, style: MarkdownStyle) -> Self {
        self.style = style;
        self
    }

    /// Whether the widget is a [`SelectableRegion`] of its own. It is by
    /// default. Turn it off inside a selection area of the app, which then
    /// selects this text with the rest.
    #[must_use]
    pub fn selectable(mut self, is_selectable: bool) -> Self {
        self.is_selectable = is_selectable;
        self
    }

    /// Called with the address of a link that someone follows, in place of
    /// [`links::open`](incular_platform::links::open). It gets only `http`,
    /// `https` and `mailto` addresses; other links are plain text.
    #[must_use]
    pub fn on_link(mut self, follow: impl Fn(&str) + 'static) -> Self {
        self.follow = Some(Rc::new(follow));
        self
    }

    /// Builds each block: `wrap` gets the block and the widget for it, and
    /// returns what to show. Return the widget itself to leave a block as it
    /// is. Blocks within quotes and lists pass through it as well.
    ///
    /// A block that stays the same is not built again, so what `wrap` captures
    /// must stay the same too, as with [`Keep`]. Read changing values, such as
    /// a theme, from a signal or in a [`Builder`].
    ///
    /// ```
    /// use incular_markdown::{Block, Markdown};
    /// use incular_config::EdgeInsets;
    /// use incular_widgets::Padding;
    ///
    /// # drop(
    /// Markdown::new("```rust\nfn main() {}\n```").wrap(|block, child| match block {
    ///     Block::Code { .. } => Padding::new(EdgeInsets::all(12.0), child).into(),
    ///     _ => child,
    /// })
    /// # );
    /// ```
    #[must_use]
    pub fn wrap<F>(mut self, wrap: F) -> Self
    where
        F: Fn(&Block, Widget) -> Widget + 'static,
    {
        self.wrap = Some((Rc::new(wrap), TypeId::of::<F>()));
        self
    }
}

impl From<Markdown> for Widget {
    fn from(value: Markdown) -> Self {
        Widget::with_mounted_value(Mounted::new, move |mounted, context| {
            mounted.links.0.replace(value.follow.clone());
            let document = match &value.content {
                Content::Document(document) => document.clone(),
                Content::Text(text) => {
                    mounted.own.replace(text);
                    mounted.own.clone()
                }
            };
            let text = context.depend_on_shared::<TextStyle>();
            let view = Rc::new(View {
                style: value.style.clone(),
                wrap: value.wrap.clone(),
                links: mounted.links.id(),
                font_size: text
                    .as_ref()
                    .map_or(TextStyle::default().size, |text| text.size),
                em: text
                    .as_ref()
                    .map_or(TextStyle::default().size, |text| text.size)
                    * context.text_scale(),
                color: text
                    .as_ref()
                    .map_or(TextStyle::default().color, |text| text.color),
            });
            let blocks = Builder::new(move |_| view.document(&document));
            let blocks = SelectionContainer::with_delegate(mounted.selection.clone(), blocks);
            if value.is_selectable {
                SelectableRegion::new(blocks).into()
            } else {
                blocks.into()
            }
        })
    }
}

/// What lives as long as the widget is on screen.
struct Mounted {
    /// The document of a widget that was given a text.
    own: MarkdownDocument,
    links: Links,
    /// Puts each block on a line of its own in the copied text.
    selection: SelectionContainerDelegate,
}

impl Mounted {
    fn new() -> Self {
        Self {
            own: MarkdownDocument::new(),
            links: Links::new(),
            selection: SelectionContainerDelegate::new()
                .combine_selected_content_with(|blocks| blocks.join("\n")),
        }
    }
}

/// The link callback of one mounted widget. Text spans want callbacks that
/// could run on any thread, so they hold this number in place of it. That also
/// keeps them equal when the app passes a new closure in each build.
struct Links(Rc<LinkSlot>);

type LinkSlot = RefCell<Option<Rc<Follow>>>;

thread_local! {
    static LINKS: RefCell<HashMap<usize, Weak<LinkSlot>>> =
        RefCell::default();
}

impl Links {
    fn new() -> Self {
        let links = Self(Rc::default());
        LINKS.with_borrow_mut(|all| all.insert(links.id(), Rc::downgrade(&links.0)));
        links
    }

    fn id(&self) -> usize {
        Rc::as_ptr(&self.0).addr()
    }

    fn follow(id: usize, address: &str) {
        let Some(links) = LINKS.with_borrow(|all| all.get(&id).and_then(Weak::upgrade)) else {
            return;
        };
        // The callback may build or remove this widget.
        let follow = links.borrow().clone();
        match follow {
            Some(follow) => follow(address),
            None => drop(incular_platform::links::open(address)),
        }
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        // The thread may be ending, and its map be gone.
        let _ = LINKS.try_with(|all| all.borrow_mut().remove(&self.id()));
    }
}

/// Everything but the blocks that decides how they look.
struct View {
    style: MarkdownStyle,
    wrap: Option<(Rc<Wrap>, TypeId)>,
    links: usize,
    font_size: f32,
    /// The font size on screen.
    em: f32,
    color: Color,
}

impl PartialEq for View {
    fn eq(&self, other: &Self) -> bool {
        let wrap = |view: &Self| view.wrap.as_ref().map(|(_, closure)| *closure);
        self.style == other.style
            && wrap(self) == wrap(other)
            && (self.links, self.font_size, self.em, self.color)
                == (other.links, other.font_size, other.em, other.color)
    }
}

impl View {
    fn document(self: &Rc<Self>, document: &MarkdownDocument) -> Widget {
        let groups = document.groups().into_iter().map(|group| {
            Keep::new(
                (group, self.clone()),
                |_, (group, view): &(Group, Rc<Self>)| view.blocks(group, view.style.block_spacing),
            )
        });
        self.stack(groups, self.style.block_spacing)
    }

    fn stack(&self, children: impl IntoIterator<Item = impl Into<Widget>>, spacing: f32) -> Widget {
        Column::new(children)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .main_axis_size(MainAxisSize::Min)
            .spacing(spacing * self.em)
            .into()
    }

    fn blocks(self: &Rc<Self>, blocks: &[Rc<Block>], spacing: f32) -> Widget {
        let blocks = blocks.iter().map(|block| {
            Keep::new(
                (block.clone(), self.clone()),
                |_, (block, view): &(Rc<Block>, Rc<Self>)| view.block(block),
            )
        });
        self.stack(blocks, spacing)
    }

    fn block(self: &Rc<Self>, block: &Block) -> Widget {
        let child = match block {
            Block::Paragraph(text) => self.text(text, TextStyle::new()).into(),
            Block::Heading { level, text } => self.heading(*level, text),
            Block::Code { text, .. } => self.code(text),
            Block::Quote(blocks) => self.indented(
                SizedBox::shrink(),
                self.blocks(blocks, self.style.block_spacing),
            ),
            Block::List(list) => self.list(list),
            Block::Table(table) => self.table(table),
            Block::Rule => Container::builder()
                .height(1.)
                .color(self.faint())
                .build()
                .into(),
        };
        match &self.wrap {
            Some((wrap, _)) => wrap(block, child),
            None => child,
        }
    }

    fn faint(&self) -> Color {
        Color {
            alpha: self.color.alpha / 4,
            ..self.color
        }
    }

    fn heading(&self, level: u8, text: &[Inline]) -> Widget {
        let size = self.style.heading_sizes[usize::from(level.clamp(1, 6)) - 1];
        let style = self.style.heading.clone().font_size(size * self.font_size);
        Semantics::new(self.text(text, style))
            .heading_level(level)
            .into()
    }

    fn code(&self, text: &str) -> Widget {
        let mut lines = text.split_inclusive('\n');
        let mut parts = Vec::with_capacity(text.len() / 1024 + 1);
        loop {
            let part: String = lines.by_ref().take(CODE_LINES).collect();
            if part.is_empty() && !parts.is_empty() {
                break;
            }
            let part = part.strip_suffix('\n').unwrap_or(&part);
            parts.push(
                Text::new(part)
                    .style(self.style.code.clone())
                    .soft_wrap(false),
            );
        }
        let code = Column::new(parts)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .main_axis_size(MainAxisSize::Min);
        SingleChildScrollView::builder()
            .scroll_direction(Axis::Horizontal)
            .child(code)
            .build()
            .into()
    }

    /// `marker` stands in the indentation before `content`.
    fn indented(&self, marker: impl Into<Widget>, content: impl Into<Widget>) -> Widget {
        Row::new([
            SizedBox::new()
                .width(self.style.indent * self.em)
                .child(marker)
                .into(),
            Widget::from(Expanded::new(content)),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into()
    }

    fn list(self: &Rc<Self>, list: &List) -> Widget {
        let spacing = self.style.block_spacing * if list.is_tight { 1. / 3. } else { 1. };
        let items = (0_u64..).zip(&list.items).map(|(index, item)| {
            let is_checked = item.checked;
            let content = self.blocks(&item.blocks, spacing);
            let marker = match (is_checked, list.start) {
                (Some(is_checked), _) => self.check_box(is_checked),
                (None, Some(start)) => Text::new(format!("{}.", start + index)).into(),
                (None, None) => Text::new("•").into(),
            };
            let item = self.indented(SelectionContainer::disabled(marker), content);
            match is_checked {
                Some(is_checked) => Semantics::new(item)
                    .container(true)
                    .checked(is_checked)
                    .into(),
                None => item,
            }
        });
        self.stack(items, spacing)
    }

    fn check_box(&self, is_checked: bool) -> Widget {
        let side = (0.8 * self.em).round();
        let line = (side / 12.).max(1.).round();
        let mut decoration = BoxDecoration::new().border(Border::all(BorderSide::new(
            self.color,
            line,
            BorderStyle::Solid,
        )));
        if is_checked {
            decoration = decoration.color(self.color);
        }
        let space = 0.2 * self.em;
        Padding::new(
            EdgeInsets::only(0., space, 0., 0.),
            Row::new([Container::builder()
                .width(side)
                .height(side)
                .decoration(decoration)
                .build()]),
        )
        .into()
    }

    fn table(&self, table: &crate::Table) -> Widget {
        let columns = table.alignments.len().max(1);
        let header = TextStyle::new().merge(&self.style.strong);
        let row = |cells: &Vec<Vec<Inline>>, style: &TextStyle| {
            cells
                .iter()
                .zip(&table.alignments)
                .map(|(cell, alignment)| {
                    let align = match alignment {
                        CellAlignment::Start => TextAlign::Start,
                        CellAlignment::Left => TextAlign::Left,
                        CellAlignment::Center => TextAlign::Center,
                        CellAlignment::Right => TextAlign::Right,
                    };
                    self.text(cell, style.clone()).align(align)
                })
                .collect::<Vec<_>>()
        };
        let mut cells = row(&table.header, &header);
        for cells_of_row in &table.rows {
            cells.extend(row(cells_of_row, &TextStyle::new()));
        }
        Table::new(columns, cells)
            .column_spacing(self.em)
            .row_spacing(self.em * 0.4)
            .into()
    }

    fn text(&self, inlines: &[Inline], style: TextStyle) -> Text {
        let spans = inlines
            .iter()
            .map(|inline| InlineSpan::from(self.span(inline)));
        Text::rich(TextSpan::empty().style(style).children(spans))
    }

    fn span(&self, inline: &Inline) -> TextSpan {
        let mut style = TextStyle::new();
        let mut decoration = TextDecoration::NONE;
        for (applies, part) in [
            (inline.is_strong, &self.style.strong),
            (inline.is_emphasized, &self.style.emphasis),
            (inline.is_struck, &self.style.strikethrough),
            (inline.is_code, &self.style.code),
            (inline.link.is_some(), &self.style.link),
        ] {
            if applies {
                style = style.merge(part);
                decoration |= part.decoration.unwrap_or_default();
            }
        }
        // A struck link has both of its lines.
        if decoration != TextDecoration::NONE {
            style = style.decoration(decoration);
        }
        let span = TextSpan::new(inline.text.as_str()).style(style);
        match &inline.link {
            Some(address) => {
                let (links, address) = (self.links, Arc::clone(address));
                span.recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, move || {
                    Links::follow(links, &address);
                }))
            }
            None => span,
        }
    }
}

use crate::{
    PageFormat,
    paint::{self, Part, Resources},
};
use incular_animation::scheduler::SeparateFrames;
use incular_config::{Constraints, EdgeInsets, TextDirection, ViewConfiguration};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{DefaultTextStyle, Directionality, TextStyle, Widget, internal::TreeError};
use krilla::{geom, metadata::Metadata, page::PageSettings};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Arc,
};

/// Points, PDF's unit, in a logical pixel.
const POINTS: f32 = 72. / 96.;
/// A widget that builds from its own layout needs another frame or two. One
/// that never rests is written as it is after this many.
const MAX_FRAMES: usize = 8;
/// The number of pages that headers and footers are told first.
const LIKELY_PAGES: usize = 10;
/// How often the pages are laid out to find how many there are.
const MAX_TRIES: usize = 8;

/// Why a document could not be written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PdfError {
    #[error("the document has no pages")]
    Empty,
    #[error("the page format has no room for content")]
    PageTooSmall,
    /// A side or margin is not a number, or is endless. Only the height of a
    /// page for [`Document::flow`] may be.
    #[error("no paper has the size of the page format")]
    PageFormat,
    /// Canvas image-filter restores need the screen renderer; the PDF
    /// writer must not silently discard the effect.
    #[error("Canvas save_layer image filters are unsupported in PDF export")]
    UnsupportedCanvasImageFilter,
    #[error("the page's widgets could not be laid out: {0}")]
    Layout(#[from] TreeError),
    /// The file writer refused something, such as a damaged font.
    #[error("the PDF could not be written: {0}")]
    Write(String),
}

/// A finished PDF file. Clones share the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Pdf {
    title: String,
    pages: usize,
    bytes: Arc<[u8]>,
}

impl Pdf {
    /// The title given to [`Document::new`].
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub const fn page_count(&self) -> usize {
        self.pages
    }

    /// The file.
    #[must_use]
    pub const fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }
}

impl std::fmt::Debug for Pdf {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Pdf")
            .field("title", &self.title)
            .field("pages", &self.pages)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl AsRef<[u8]> for Pdf {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

/// Which page a header or footer is for. Counts from one, over the whole
/// document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PageNumber {
    pub number: usize,
    pub total: usize,
}

type Band = Box<dyn Fn(PageNumber) -> Widget>;
type Wrap = Box<dyn Fn(Widget) -> Widget>;

/// What the sections hold, by their place in the document: a page's widget for
/// one size, or all blocks, with their sizes. It is laid out only once.
type Content = HashMap<usize, Vec<(DisplayList, Size)>>;

enum Section {
    Widget(PageFormat, Widget),
    Flow(PageFormat, Vec<Widget>),
    Scene(PageFormat, DisplayList),
}

/// A document in the making: pages of widgets.
///
/// Widgets are laid out once, without a window. Their text is black and
/// reads from left to right. They see no theme of the app; [`Self::wrap`]
/// gives them one. Images must be loaded by then, so use ones that are in memory. Animations
/// are written as they start.
#[must_use = "`build` writes the file"]
pub struct Document {
    title: String,
    author: Option<String>,
    language: Option<String>,
    header: Option<Band>,
    footer: Option<Band>,
    wrap: Option<Wrap>,
    sections: Vec<Section>,
}

impl Document {
    /// A document without pages. Viewers and print queues show the title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            author: None,
            language: None,
            header: None,
            footer: None,
            wrap: None,
            sections: Vec::new(),
        }
    }

    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// The language of the text, such as `en-US`, for screen readers.
    pub fn language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Puts something around every widget of the document: a theme, a text
    /// style, or a `Directionality` for text from right to left.
    pub fn wrap<W: Into<Widget>>(mut self, wrap: impl Fn(Widget) -> W + 'static) -> Self {
        self.wrap = Some(Box::new(move |widget| wrap(widget).into()));
        self
    }

    /// Adds one page. The widget gets the size that the margins leave, as an
    /// app gets that of its window. What does not fit is cut off.
    pub fn page(mut self, format: PageFormat, content: impl Into<Widget>) -> Self {
        self.sections.push(Section::Widget(format, content.into()));
        self
    }

    /// Adds as many pages as `blocks` need, one block below the other. A
    /// block moves to the next page when it does not fit, so give a list its
    /// rows and a report its paragraphs. One that is taller than a page is
    /// cut where the page ends and goes on after it.
    ///
    /// Each block is as wide as the margins allow and as high as it likes.
    ///
    /// On paper of endless height, such as a receipt printer's roll of
    /// `PageFormat::millimeters(80., f32::INFINITY)`, all go on one page that
    /// ends after the last.
    pub fn flow<W: Into<Widget>>(
        mut self,
        format: PageFormat,
        blocks: impl IntoIterator<Item = W>,
    ) -> Self {
        let blocks = blocks.into_iter().map(Into::into).collect();
        self.sections.push(Section::Flow(format, blocks));
        self
    }

    /// Adds one page with paint commands, such as a scene that an app has
    /// drawn already. Their origin is where the margins meet.
    pub fn scene(mut self, format: PageFormat, scene: DisplayList) -> Self {
        self.sections.push(Section::Scene(format, scene));
        self
    }

    /// Draws a widget at the top of the content of every page. The page's own
    /// content gets the room that is left.
    ///
    /// Headers and footers may differ in height from page to page. Each is
    /// built more than once, until the number of pages is known.
    pub fn header<W: Into<Widget>>(mut self, build: impl Fn(PageNumber) -> W + 'static) -> Self {
        self.header = Some(Box::new(move |page| build(page).into()));
        self
    }

    /// Draws a widget at the bottom of the content of every page.
    ///
    /// ```
    /// # use incular_pdf::{Document, PageFormat};
    /// # use incular_widgets::Text;
    /// let report = Document::new("Report")
    ///     .footer(|page| Text::new(format!("{} of {}", page.number, page.total)))
    ///     .flow(PageFormat::A4, (1..=80).map(|row| Text::new(format!("Row {row}"))));
    /// assert_eq!(report.build()?.page_count(), 2);
    /// # Ok::<(), incular_pdf::PdfError>(())
    /// ```
    pub fn footer<W: Into<Widget>>(mut self, build: impl Fn(PageNumber) -> W + 'static) -> Self {
        self.footer = Some(Box::new(move |page| build(page).into()));
        self
    }

    /// Lays the pages out and writes the file.
    ///
    /// Call this on the UI thread. It takes a moment for a long document.
    pub fn build(self) -> Result<Pdf, PdfError> {
        let pages = {
            let _frames = SeparateFrames::enter();
            self.lay_out()?
        };
        let count = pages.len();
        let mut file = krilla::Document::new();
        let mut resources = Resources::default();
        for page in pages {
            page.write(&mut file, &mut resources)?;
        }
        let mut metadata = Metadata::new()
            .title(self.title.clone())
            .creator("Incular".into());
        if let Some(author) = self.author {
            metadata = metadata.authors(vec![author]);
        }
        if let Some(language) = self.language {
            metadata = metadata.language(language);
        }
        file.set_metadata(metadata);
        let bytes = file
            .finish()
            .map_err(|error| PdfError::Write(error.to_string()))?;
        Ok(Pdf {
            title: self.title,
            pages: count,
            bytes: bytes.into(),
        })
    }

    /// Lays everything out for as many pages as it then takes: how high a
    /// header is may depend on how many there are.
    fn lay_out(&self) -> Result<Vec<Page>, PdfError> {
        if self.sections.is_empty() {
            return Err(PdfError::Empty);
        }
        let mut content = HashMap::new();
        let mut tried: Vec<(usize, usize)> = Vec::new();
        let mut total = LIKELY_PAGES;
        while tried.len() < MAX_TRIES && !tried.iter().any(|(known, _)| *known == total) {
            let pages = self.pages(total, &mut content)?;
            let count = pages.len();
            if count == total || (self.header.is_none() && self.footer.is_none()) {
                return Ok(pages);
            }
            tried.push((total, count));
            total = count;
        }
        // No number comes out as itself, as when a footer with the sum needs
        // another page, and without that footer the page is not needed. The
        // footer then gets a page of its own.
        let total = tried
            .iter()
            .filter(|(total, count)| count < total)
            .map(|(total, _)| *total)
            .min()
            .unwrap_or(total);
        let mut pages = self.pages(total, &mut content)?;
        while let Some(last) = pages.last()
            && pages.len() < total
        {
            let blank = self.blank(last.format, pages.len() + 1, total)?;
            pages.push(blank);
        }
        Ok(pages)
    }

    /// The pages of all sections, when the document is said to have `total`.
    fn pages(&self, total: usize, content: &mut Content) -> Result<Vec<Page>, PdfError> {
        let mut pages = Vec::new();
        for (index, section) in self.sections.iter().enumerate() {
            let number = pages.len() + 1;
            match section {
                Section::Widget(format, widget) => {
                    let page = self.blank(*format, number, total)?;
                    let size = page.area.size;
                    let known = content.get(&index).filter(|known| known[0].1 == size);
                    let list = if let Some(known) = known {
                        known[0].0.clone()
                    } else {
                        let laid_out = self.laid_out(widget.clone(), Constraints::tight(size))?;
                        content.insert(index, vec![(laid_out.0.clone(), size)]);
                        laid_out.0
                    };
                    pages.push(page.with(&list, size, 0.));
                }
                Section::Scene(format, scene) => {
                    let page = self.blank(*format, number, total)?;
                    let size = page.area.size;
                    pages.push(page.with(scene, size, 0.));
                }
                Section::Flow(format, blocks) => {
                    if let Entry::Vacant(entry) = content.entry(index) {
                        let width = format.content_size().width;
                        if !(width > 0. && width.is_finite()) {
                            return Err(PdfError::PageFormat);
                        }
                        let blocks = blocks
                            .iter()
                            .map(|block| self.measured(block.clone(), width));
                        entry.insert(blocks.collect::<Result<_, _>>()?);
                    }
                    let blocks = &content[&index];
                    let format = if format.size().height == f32::INFINITY {
                        self.endless(*format, blocks, number, total)?
                    } else {
                        *format
                    };
                    self.stack(&mut pages, format, blocks, total)?;
                }
            }
        }
        Ok(pages)
    }

    /// Stacks `blocks` on new pages, on the next one as each fills up.
    fn stack(
        &self,
        pages: &mut Vec<Page>,
        format: PageFormat,
        blocks: &[(DisplayList, Size)],
        total: usize,
    ) -> Result<(), PdfError> {
        let mut page = self.blank(format, pages.len() + 1, total)?;
        let mut turn = |page: &mut Page| -> Result<(), PdfError> {
            let next = self.blank(format, pages.len() + 2, total)?;
            pages.push(std::mem::replace(page, next));
            Ok(())
        };
        let mut used = 0.;
        for (list, size) in blocks {
            // Layout adds up rounded heights.
            const SLACK: f32 = 0.01;
            if used > 0. && used + size.height > page.area.size.height + SLACK {
                turn(&mut page)?;
                used = 0.;
            }
            let mut cut = 0.;
            loop {
                page = page.with(list, *size, used - cut);
                let room = page.area.size.height;
                if size.height - cut <= room + SLACK {
                    break;
                }
                cut += room;
                turn(&mut page)?;
            }
            used += size.height - cut;
        }
        pages.push(page);
        Ok(())
    }

    /// The format of an endless roll, cut off after `blocks`.
    fn endless(
        &self,
        format: PageFormat,
        blocks: &[(DisplayList, Size)],
        number: usize,
        total: usize,
    ) -> Result<PageFormat, PdfError> {
        let page = PageNumber { number, total };
        let mut height: f32 = blocks.iter().map(|(_, size)| size.height).sum();
        for band in [&self.header, &self.footer].into_iter().flatten() {
            height += self
                .measured(band(page), format.content_size().width)?
                .1
                .height;
        }
        let EdgeInsets { top, bottom, .. } = format.margins();
        let size = Size {
            width: format.size().width,
            height: (top + height + bottom).ceil().max(top + bottom + 1.),
        };
        Ok(PageFormat::new(size).margin(format.margins()))
    }

    /// A page with nothing but its header and footer.
    fn blank(&self, format: PageFormat, number: usize, total: usize) -> Result<Page, PdfError> {
        let EdgeInsets {
            left,
            top,
            right,
            bottom,
        } = format.margins();
        let paper = format.size();
        if ![paper.width, paper.height, left, top, right, bottom]
            .iter()
            .all(|length| length.is_finite())
        {
            return Err(PdfError::PageFormat);
        }
        let content = format.content_size();
        if !(content.width > 0. && content.height > 0.) {
            return Err(PdfError::PageTooSmall);
        }
        let page = PageNumber {
            number,
            // A page after the last one so far is hardly the last itself.
            total: if number > total { number + 1 } else { total },
        };
        let paper = Rect::from_origin_size(Offset::ZERO, paper);
        let mut parts = Vec::new();
        let mut area = Rect::from_origin_size(Offset::new(left, top), content);
        if let Some(header) = &self.header {
            let (list, size) = self.measured(header(page), content.width)?;
            parts.push(Part {
                list,
                size,
                at: area.origin,
                seen: paper,
            });
            area.origin.y += size.height;
            area.size.height -= size.height;
        }
        let mut last = None;
        if let Some(footer) = &self.footer {
            let (list, size) = self.measured(footer(page), content.width)?;
            last = Some(Part {
                list,
                size,
                at: Offset::new(left, top + content.height - size.height),
                seen: paper,
            });
            area.size.height -= size.height;
        }
        if area.size.height < 1. {
            return Err(PdfError::PageTooSmall);
        }
        Ok(Page {
            format,
            area,
            parts,
            footer: last,
        })
    }

    /// Lays `widget` out as wide as `width` and as high as it likes.
    fn measured(&self, widget: Widget, width: f32) -> Result<(DisplayList, Size), PdfError> {
        self.laid_out(widget, Constraints::new(width, width, 0., f32::INFINITY))
    }

    fn laid_out(
        &self,
        widget: Widget,
        constraints: Constraints,
    ) -> Result<(DisplayList, Size), PdfError> {
        let widget = match &self.wrap {
            Some(wrap) => wrap(widget),
            None => widget,
        };
        let mut runtime = Runtime::new(on_paper(widget))?;
        let view = ViewConfiguration::new(constraints, constraints, 1.)
            .expect("one is a valid pixel ratio");
        let now = Instant::now();
        let mut frame = runtime.run_configured_view_frame_at(view, now)?;
        for _ in 1..MAX_FRAMES {
            if !runtime.frame_requested() {
                break;
            }
            frame = runtime.run_configured_view_frame_at(view, now)?;
        }
        let (list, _, geometry) = frame;
        Ok((list, geometry.logical_size))
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Document")
            .field("title", &self.title)
            .field("sections", &self.sections.len())
            .finish_non_exhaustive()
    }
}

/// What a widget reads from around it when the document says nothing: black
/// text from left to right.
fn on_paper(widget: Widget) -> Widget {
    let black = TextStyle::default().color(Color::BLACK);
    Directionality::new(TextDirection::Ltr, DefaultTextStyle::new(black, widget)).into()
}

/// A page's drawings from the top to the bottom.
struct Page {
    format: PageFormat,
    /// What the header and the footer leave of the content.
    area: Rect,
    parts: Vec<Part>,
    footer: Option<Part>,
}

impl Page {
    /// Adds `list` of `size`, `down` from the top of the content.
    fn with(mut self, list: &DisplayList, size: Size, down: f32) -> Self {
        self.parts.push(Part {
            list: list.clone(),
            size,
            at: self.area.origin + Offset::new(0., down),
            seen: self.area,
        });
        self
    }

    fn write(
        mut self,
        file: &mut krilla::Document,
        resources: &mut Resources,
    ) -> Result<(), PdfError> {
        self.parts.extend(self.footer.take());
        if self
            .parts
            .iter()
            .any(|part| contains_canvas_image_filter(&part.list))
        {
            return Err(PdfError::UnsupportedCanvasImageFilter);
        }
        let Size { width, height } = self.format.size();
        let settings =
            PageSettings::from_wh(width * POINTS, height * POINTS).ok_or(PdfError::PageTooSmall)?;
        let mut page = file.start_page_with(settings);
        let mut surface = page.surface();
        surface.push_transform(&geom::Transform::from_scale(POINTS, POINTS));
        for (index, part) in self.parts.iter().enumerate() {
            let seen = part.seen;
            let mut clip = geom::PathBuilder::new();
            if let Some(rect) = geom::Rect::from_xywh(
                seen.origin.x,
                seen.origin.y,
                seen.size.width,
                seen.size.height,
            ) {
                clip.push_rect(rect);
            }
            let Some(clip) = clip.finish() else {
                continue;
            };
            surface.push_clip_path(&clip, &krilla::paint::FillRule::NonZero);
            paint::draw(&mut surface, resources, part, &self.parts[..index]);
            surface.pop();
        }
        surface.pop();
        surface.finish();
        page.finish();
        Ok(())
    }
}

// A retained LayerImage can itself contain more paint recordings. Check the
// entire document before entering either its vector or raster PDF paths.
fn contains_canvas_image_filter(list: &DisplayList) -> bool {
    use incular_rendering::PaintCommand;
    if !list.may_contain_canvas_filter() {
        return false;
    }
    let mut pending = vec![list];
    let mut seen = std::collections::HashSet::new();
    while let Some(list) = pending.pop() {
        if !list.may_contain_canvas_filter() || !seen.insert(std::ptr::from_ref(list)) {
            continue;
        }
        for command in incular_rendering::expand_pictures(list.commands()) {
            match command {
                PaintCommand::PushCanvasFilterLayer { .. } => return true,
                PaintCommand::LayerImage { image, .. } => pending.push(image.display_list()),
                _ => {}
            }
        }
    }
    false
}

use crate::{
    PageFormat,
    paint::{self, Resources},
};
use incular_config::{Constraints, EdgeInsets, TextDirection, ViewConfiguration};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{DefaultTextStyle, Directionality, TextStyle, Widget, internal::TreeError};
use krilla::{geom, metadata::Metadata, page::PageSettings};
use std::sync::Arc;

/// Points, PDF's unit, in a logical pixel.
const POINTS: f32 = 72. / 96.;
/// A widget that builds from its own layout needs another frame or two. One
/// that never rests is written as it is after this many.
const MAX_FRAMES: usize = 8;

/// Why a document could not be written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PdfError {
    #[error("the document has no pages")]
    Empty,
    #[error("the page format has no room for content")]
    PageTooSmall,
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
        let pages = self.lay_out()?;
        let mut file = krilla::Document::new();
        let mut resources = Resources::default();
        for page in &pages {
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
            pages: pages.len(),
            bytes: bytes.into(),
        })
    }

    fn lay_out(&self) -> Result<Vec<Page>, PdfError> {
        if self.sections.is_empty() {
            return Err(PdfError::Empty);
        }
        let mut pages = Vec::new();
        for section in &self.sections {
            let format = match section {
                Section::Widget(format, _)
                | Section::Flow(format, _)
                | Section::Scene(format, _) => *format,
            };
            let content = format.content_size();
            if !(content.width > 0. && content.height > 0.) {
                return Err(PdfError::PageTooSmall);
            }
            // The number of pages is known only once all are laid out, so the
            // bands are measured with a number of the likely length.
            let probe = PageNumber {
                number: 10,
                total: 10,
            };
            let height = |band: &Option<Band>| -> Result<f32, PdfError> {
                band.as_ref().map_or(Ok(0.), |band| {
                    Ok(self.measured(band(probe), content.width)?.1.height)
                })
            };
            let (header, footer) = (height(&self.header)?, height(&self.footer)?);
            let area = Rect::from_origin_size(
                Offset::new(format.margins().left, format.margins().top + header),
                Size::new(content.width, (content.height - header - footer).max(0.)),
            );
            if area.size.height <= 0. {
                return Err(PdfError::PageTooSmall);
            }
            let page = Page {
                format,
                parts: Vec::new(),
            };
            match section {
                Section::Widget(_, widget) => pages.push(
                    page.with(
                        self.laid_out(widget.clone(), Constraints::tight(area.size))?
                            .0,
                        area.origin,
                        area,
                    ),
                ),
                Section::Scene(_, scene) => {
                    pages.push(page.with(scene.clone(), area.origin, area));
                }
                Section::Flow(_, blocks) => self.stack(&mut pages, &page, blocks, area)?,
            }
        }
        let total = pages.len();
        for (index, page) in pages.iter_mut().enumerate() {
            let number = PageNumber {
                number: index + 1,
                total,
            };
            let content = page.format.content_size();
            let EdgeInsets { left, top, .. } = page.format.margins();
            let paper = Rect::from_origin_size(Offset::ZERO, page.format.size());
            if let Some(header) = &self.header {
                let (list, _) = self.measured(header(number), content.width)?;
                page.parts.push((list, Offset::new(left, top), paper));
            }
            if let Some(footer) = &self.footer {
                let (list, size) = self.measured(footer(number), content.width)?;
                let at = Offset::new(left, top + content.height - size.height);
                page.parts.push((list, at, paper));
            }
        }
        Ok(pages)
    }

    /// Stacks `blocks` in `area`, on new pages like `blank` as each fills up.
    fn stack(
        &self,
        pages: &mut Vec<Page>,
        blank: &Page,
        blocks: &[Widget],
        area: Rect,
    ) -> Result<(), PdfError> {
        let mut page = blank.clone();
        let mut used = 0.;
        for block in blocks {
            let (list, size) = self.measured(block.clone(), area.size.width)?;
            // Layout adds up rounded heights.
            const SLACK: f32 = 0.01;
            if used > 0. && used + size.height > area.size.height + SLACK {
                pages.push(std::mem::replace(&mut page, blank.clone()));
                used = 0.;
            }
            let mut cut = 0.;
            loop {
                let at = area.origin + Offset::new(0., used - cut);
                page.parts.push((list.clone(), at, area));
                if size.height - cut <= area.size.height + SLACK {
                    break;
                }
                cut += area.size.height;
                pages.push(std::mem::replace(&mut page, blank.clone()));
            }
            used += size.height - cut;
        }
        pages.push(page);
        Ok(())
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

/// A page's drawings, each with where it goes and what can be seen of it.
#[derive(Clone)]
struct Page {
    format: PageFormat,
    parts: Vec<(DisplayList, Offset, Rect)>,
}

impl Page {
    fn with(mut self, list: DisplayList, at: Offset, seen: Rect) -> Self {
        self.parts.push((list, at, seen));
        self
    }

    fn write(
        &self,
        file: &mut krilla::Document,
        resources: &mut Resources,
    ) -> Result<(), PdfError> {
        let Size { width, height } = self.format.size();
        let settings =
            PageSettings::from_wh(width * POINTS, height * POINTS).ok_or(PdfError::PageTooSmall)?;
        let mut page = file.start_page_with(settings);
        let mut surface = page.surface();
        surface.push_transform(&geom::Transform::from_scale(POINTS, POINTS));
        for (list, at, seen) in &self.parts {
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
            paint::draw(&mut surface, resources, list, *at, *seen);
            surface.pop();
        }
        surface.pop();
        surface.finish();
        page.finish();
        Ok(())
    }
}

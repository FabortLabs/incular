//! What [`Markdown`](crate::Markdown) adds to the style of the text around it.

use incular_text::{FontFamily, FontStyle, FontWeight, TextDecoration, TextStyle};

/// How the parts of a document look.
///
/// Each text style goes on top of the
/// [`DefaultTextStyle`](incular_widgets::DefaultTextStyle) around the widget.
/// The default says no more than the structure needs: bold and larger headings,
/// a monospace font for code, and underlined links. Lengths are in `em`, the
/// font size of the surrounding text.
///
/// ```
/// use incular_markdown::{Markdown, MarkdownStyle};
/// use incular_core::Color;
/// use incular_text::TextStyle;
///
/// let blue = TextStyle::new().color(Color::rgba(30, 90, 220, 255));
/// let style = MarkdownStyle { link: blue, ..MarkdownStyle::default() };
/// # drop(
/// Markdown::new("[a link](https://example.com)").style(style)
/// # );
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownStyle {
    pub heading: TextStyle,
    /// The font sizes of headings from level 1 to 6, in `em`.
    pub heading_sizes: [f32; 6],
    pub strong: TextStyle,
    pub emphasis: TextStyle,
    pub strikethrough: TextStyle,
    /// Code within text and in blocks.
    pub code: TextStyle,
    pub link: TextStyle,
    /// The space between blocks. The items of a tight list have a third of it.
    pub block_spacing: f32,
    /// How far the content of quotes and list items stands from the start.
    pub indent: f32,
}

impl Default for MarkdownStyle {
    fn default() -> Self {
        let bold = TextStyle::new().font_weight(FontWeight::BOLD);
        Self {
            heading: bold.clone(),
            heading_sizes: [2., 1.5, 1.25, 1.1, 1., 0.9],
            strong: bold,
            emphasis: TextStyle::new().font_style(FontStyle::Italic),
            strikethrough: TextStyle::new().decoration(TextDecoration::LINE_THROUGH),
            code: TextStyle::new().family(FontFamily::Monospace),
            link: TextStyle::new().decoration(TextDecoration::UNDERLINE),
            block_spacing: 0.75,
            indent: 1.75,
        }
    }
}

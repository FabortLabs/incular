//! Writes Incular widgets and scenes to PDF files.
//!
//! A page is laid out like a window and its paint commands are written to the
//! file instead of the screen: text stays text that can be selected and
//! searched, and shapes stay shapes at every zoom. What PDF has no words for,
//! such as a blur, becomes a picture of just that part.
//!
//! ```
//! use incular_pdf::{Document, PageFormat};
//! use incular_widgets::Text;
//!
//! let pdf = Document::new("Invoice 42")
//!     .page(PageFormat::A4, Text::new("Thank you for your order"))
//!     .build()?;
//! assert!(pdf.bytes().starts_with(b"%PDF"));
//! # Ok::<(), incular_pdf::PdfError>(())
//! ```
//!
//! Sizes are in logical pixels, 96 to the inch, so a widget is as large on
//! paper as the design says: 16 pixels of text are 12 points.

mod color;
mod document;
mod font;
mod format;
mod geometry;
mod paint;
mod picture;
mod scope;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod tests;

pub use document::{Document, PageNumber, Pdf, PdfError};
pub use format::PageFormat;

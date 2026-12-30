//! What an app hands over to be printed.

use std::{fmt, sync::Arc};

/// What to print: a finished PDF and the name the print queue shows. A clone
/// shares the PDF.
#[derive(Clone, PartialEq, Eq)]
pub struct PrintJob {
    name: String,
    pdf: Arc<[u8]>,
}

impl PrintJob {
    /// An empty `name` becomes "Document", because Android refuses it.
    #[must_use]
    pub fn new(name: impl Into<String>, pdf: impl Into<Arc<[u8]>>) -> Self {
        let mut name = name.into();
        if name.trim().is_empty() {
            "Document".clone_into(&mut name);
        }
        Self {
            name,
            pdf: pdf.into(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn pdf(&self) -> &[u8] {
        &self.pdf
    }

    pub(crate) fn is_pdf(&self) -> bool {
        self.pdf.starts_with(b"%PDF-")
    }
}

/// Prints under the document's title.
#[cfg(feature = "pdf")]
impl From<incular_pdf::Pdf> for PrintJob {
    fn from(pdf: incular_pdf::Pdf) -> Self {
        Self::from(&pdf)
    }
}

/// Prints under the document's title. Shares the file, so the app can keep
/// it to print again or to save.
#[cfg(feature = "pdf")]
impl From<&incular_pdf::Pdf> for PrintJob {
    fn from(pdf: &incular_pdf::Pdf) -> Self {
        Self::new(pdf.title(), pdf.bytes().clone())
    }
}

impl fmt::Debug for PrintJob {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PrintJob")
            .field("name", &self.name)
            .field("bytes", &self.pdf.len())
            .finish()
    }
}

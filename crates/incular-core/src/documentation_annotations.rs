//! Borrowed documentation metadata that can also be declared in constants.

/// Ordered sections of an entry in the documentation index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Category<'a> {
    pub sections: &'a [&'a str],
}

impl<'a> Category<'a> {
    #[must_use]
    pub const fn new(sections: &'a [&'a str]) -> Self {
        Self { sections }
    }
}

/// Location of the image associated with a documentation entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocumentationIcon<'a> {
    pub url: &'a str,
}

impl<'a> DocumentationIcon<'a> {
    /// Stores the supplied text as-is, without parsing or fetching the URL.
    #[must_use]
    pub const fn new(url: &'a str) -> Self {
        Self { url }
    }
}

/// A short description used when indexing a documentation entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Summary<'a> {
    pub text: &'a str,
}

impl<'a> Summary<'a> {
    #[must_use]
    pub const fn new(text: &'a str) -> Self {
        Self { text }
    }
}

//! Routes as an enum: paths are read into it, printed from it, and checked
//! when the app is compiled.

mod pages;
mod path;
mod router;
mod shell;

pub use path::{RouteReader, RouteWriter};
pub use router::AppRouter;
pub use shell::RouterTabs;

use incular_core::{FlutterError, FlutterErrorDetails};
use incular_widgets::RouteInformation;
use path::RoutePath;
use std::{fmt, str::FromStr};

/// The routes of an app, which `#[derive(Routes)]` implements for an enum.
///
/// ```ignore
/// #[derive(Clone, Routes)]
/// enum AppRoute {
///     #[route("/")]
///     Home,
///     #[route("/notes/{id}?{tab}")]
///     Note { id: u64, tab: Option<String> },
///     #[route("/settings/{..page}")]
///     Settings { page: SettingsRoute },
///     #[route("/{..path}")]
///     NotFound { path: String },
/// }
/// ```
///
/// [`AppRouter`] shows the page of a route. `String` implements this too and
/// takes any path, for the pages of a `{..path}`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a set of routes",
    label = "not a set of routes",
    note = "add `#[derive(Clone, Routes)]` to the enum; `{{..name}}` takes such an enum or a `String`"
)]
pub trait Routes: Clone + 'static {
    /// What the paths look like, as written in `#[route("...")]`.
    const PATTERNS: &'static [&'static str];

    #[doc(hidden)]
    fn read(reader: RouteReader<'_>) -> Option<Self>;

    #[doc(hidden)]
    fn write(&self, writer: &mut RouteWriter);

    /// Reads a path such as `/notes/3?tab=history`. Where several routes fit,
    /// fixed text wins over a parameter and a parameter over `{..rest}`,
    /// whatever their order in the enum.
    fn from_path(path: &str) -> Result<Self, RouteError> {
        read(path, false).ok_or_else(|| RouteError::new(path, Self::PATTERNS))
    }

    /// Reads the route a link, the browser or saved state names. The site of a
    /// web address is left out. In an app's own scheme the host starts the
    /// path, so `notes://today/1` is `/today/1`.
    fn from_information(information: &RouteInformation) -> Result<Self, RouteError> {
        Self::from_path(&path::of_uri(information.uri()))
    }

    /// The path of this route, with special characters escaped.
    fn to_path(&self) -> String {
        let mut writer = RouteWriter::default();
        self.write(&mut writer);
        writer.finish()
    }
}

/// `exact` leaves out routes that end in a `{..rest}` of text, which fit
/// everything.
fn read<R: Routes>(path: &str, exact: bool) -> Option<R> {
    let path = RoutePath::parse(path)?;
    R::read(RouteReader::new(&path, exact))
}

/// The routes above `route`, from the top: `/` and `/notes` for `/notes/3`.
fn parents<R: Routes>(route: &R) -> Vec<R> {
    let path = route.to_path();
    let end = path.find(['?', '#']).unwrap_or(path.len());
    let path = &path[..end];
    if path == "/" {
        return Vec::new();
    }
    path.match_indices('/')
        .filter_map(|(index, _)| read(&path[..index.max(1)], true))
        .collect()
}

impl Routes for String {
    const PATTERNS: &'static [&'static str] = &["/{..path}"];

    fn read(reader: RouteReader<'_>) -> Option<Self> {
        reader.text()
    }

    fn write(&self, writer: &mut RouteWriter) {
        writer.text(self);
    }
}

/// A value inside a path: anything with `FromStr` and `Display`, such as
/// numbers, `String`, `bool` and `Uuid`.
///
/// `#[derive(RouteParam)]` writes both for an enum without fields, whose names
/// become lowercase words: `SortBy::LastEdit` is `last-edit`.
pub trait RouteParam: FromStr + fmt::Display {}

impl<T: FromStr + fmt::Display> RouteParam for T {}

/// Text that is no route, or no value of a `#[derive(RouteParam)]` enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteError {
    given: Box<str>,
    expected: &'static [&'static str],
}

impl RouteError {
    #[doc(hidden)]
    #[must_use]
    pub fn new(given: &str, expected: &'static [&'static str]) -> Self {
        Self {
            given: given.into(),
            expected,
        }
    }

    /// The text that did not fit.
    #[must_use]
    pub fn given(&self) -> &str {
        &self.given
    }

    /// What would have.
    #[must_use]
    pub const fn expected(&self) -> &'static [&'static str] {
        self.expected
    }
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is none of ", self.given)?;
        for (index, expected) in self.expected.iter().enumerate() {
            let comma = if index == 0 { "" } else { ", " };
            write!(f, "{comma}{expected:?}")?;
        }
        Ok(())
    }
}

impl std::error::Error for RouteError {}

fn report(message: String) {
    if cfg!(debug_assertions) {
        FlutterError::report_error(&FlutterErrorDetails::new(message).library("navigation"));
    }
}

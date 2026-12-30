//! Reads and writes the parts of a path for the code `#[derive(Routes)]` makes.

use super::{RouteParam, Routes};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::{borrow::Cow, fmt::Display};
use url::{Position, Url, form_urlencoded};

const QUERY: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~')
    .remove(b'!')
    .remove(b'$')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b',')
    .remove(b':')
    .remove(b';')
    .remove(b'@')
    .remove(b'/')
    .remove(b'?');
/// A slash or question mark in a value would end the segment.
const SEGMENT: &AsciiSet = &QUERY
    .remove(b'&')
    .remove(b'+')
    .remove(b'=')
    .add(b'/')
    .add(b'?');

/// The path, query and fragment that `uri` names inside the app.
pub(super) fn of_uri(uri: &str) -> Cow<'_, str> {
    let Ok(url) = Url::parse(uri) else {
        return uri.into();
    };
    if url.cannot_be_a_base() {
        return format!("/{}", &url[Position::BeforePath..]).into();
    }
    match url.host_str() {
        Some(host) if !matches!(url.scheme(), "http" | "https") => {
            format!("/{host}{}", &url[Position::BeforePath..])
        }
        // As a browser shows it, unless the paths are the routes.
        Some(_)
            if url
                .fragment()
                .is_some_and(|fragment| fragment.starts_with('/')) =>
        {
            url[Position::BeforeFragment..].to_owned()
        }
        _ => url[Position::BeforePath..].to_owned(),
    }
    .into()
}

fn decode(text: &str) -> Option<Cow<'_, str>> {
    percent_decode_str(text).decode_utf8().ok()
}

pub(super) struct RoutePath<'a> {
    segments: Vec<Cow<'a, str>>,
    query: &'a str,
    fragment: Option<Cow<'a, str>>,
}

impl<'a> RoutePath<'a> {
    /// `None` if an escape is not UTF-8.
    pub(super) fn parse(path: &'a str) -> Option<Self> {
        let (path, fragment) = match path.split_once('#') {
            Some((path, fragment)) => (path, Some(decode(fragment)?)),
            None => (path, None),
        };
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let path = path.strip_prefix('/').unwrap_or(path);
        let path = path.strip_suffix('/').unwrap_or(path);
        let segments = if path.is_empty() {
            Vec::new()
        } else {
            path.split('/').map(decode).collect::<Option<_>>()?
        };
        Some(Self {
            segments,
            query,
            fragment,
        })
    }
}

/// What is left of a path to read.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RouteReader<'a> {
    path: &'a RoutePath<'a>,
    from: usize,
    exact: bool,
}

impl<'a> RouteReader<'a> {
    pub(super) const fn new(path: &'a RoutePath<'a>, exact: bool) -> Self {
        Self {
            path,
            from: 0,
            exact,
        }
    }

    fn segments(self) -> &'a [Cow<'a, str>] {
        &self.path.segments[self.from..]
    }

    /// Whether the segments are `shape`, with `None` for a parameter. More may
    /// follow if there is a `rest`.
    #[must_use]
    pub fn fits(self, shape: &[Option<&str>], rest: bool) -> bool {
        let segments = self.segments();
        (segments.len() == shape.len() || rest && segments.len() > shape.len())
            && shape
                .iter()
                .zip(segments)
                .all(|(shape, segment)| shape.is_none_or(|text| text == segment))
    }

    #[must_use]
    pub fn segment<T: RouteParam>(self, index: usize) -> Option<T> {
        self.segments().get(index)?.parse().ok()
    }

    /// The first value under `key` that is a `T`.
    #[must_use]
    pub fn query<T: RouteParam>(self, key: &str) -> Option<T> {
        self.queries(key).next()
    }

    /// All values under `key` that are a `T`.
    #[must_use]
    pub fn query_all<T: RouteParam>(self, key: &str) -> Vec<T> {
        self.queries(key).collect()
    }

    fn queries<T: RouteParam>(self, key: &str) -> impl Iterator<Item = T> {
        form_urlencoded::parse(self.path.query.as_bytes())
            .filter(move |(name, _)| name == key)
            .filter_map(|(_, value)| value.parse().ok())
    }

    #[must_use]
    pub fn fragment<T: RouteParam>(self) -> Option<T> {
        self.path.fragment.as_ref()?.parse().ok()
    }

    /// Reads what follows the first `count` segments.
    #[must_use]
    pub fn rest<R: Routes>(self, count: usize) -> Option<R> {
        R::read(Self {
            from: self.from + count,
            ..self
        })
    }

    pub(super) fn text(self) -> Option<String> {
        (!self.exact).then(|| self.segments().join("/"))
    }
}

/// A path that is being written.
#[doc(hidden)]
#[derive(Default)]
pub struct RouteWriter {
    path: String,
    query: String,
    fragment: String,
}

impl RouteWriter {
    pub fn segment(&mut self, value: &(impl Display + ?Sized)) {
        self.path.push('/');
        self.path
            .extend(utf8_percent_encode(&value.to_string(), SEGMENT));
    }

    pub fn query(&mut self, key: &str, value: &impl Display) {
        self.query
            .push(if self.query.is_empty() { '?' } else { '&' });
        self.query.extend(utf8_percent_encode(key, QUERY));
        self.query.push('=');
        self.query
            .extend(utf8_percent_encode(&value.to_string(), QUERY));
    }

    pub fn fragment(&mut self, value: &impl Display) {
        self.fragment = format!("#{}", utf8_percent_encode(&value.to_string(), QUERY));
    }

    pub(super) fn text(&mut self, path: &str) {
        let path = path.strip_prefix('/').unwrap_or(path);
        if !path.is_empty() {
            path.split('/').for_each(|segment| self.segment(segment));
        }
    }

    pub(super) fn finish(mut self) -> String {
        if self.path.is_empty() {
            self.path.push('/');
        }
        self.path + &self.query + &self.fragment
    }
}

//! Project root classification for inspector source locations.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use crate::uri_escapes::normalize_percent_escapes;

/// Flutter-style project roots for labeling source locations in an inspector.
/// Classification follows URI path prefixes and does not access files.
/// It is a diagnostic hint, not a filesystem permission check.
#[derive(Default)]
pub struct FlutterInspectorProjectRoots {
    roots: Option<Vec<String>>,
    local_cache: RefCell<HashMap<String, bool>>,
}

impl FlutterInspectorProjectRoots {
    /// Current canonical URI paths, with a new batch ordered before earlier roots.
    #[must_use]
    pub fn directories(&self) -> &[String] {
        self.roots.as_deref().unwrap_or_default()
    }

    /// Adds each root once, treating file URI and plain path spellings alike.
    pub fn add(&mut self, directories: impl IntoIterator<Item = impl AsRef<str>>) {
        let mut roots = directories
            .into_iter()
            .map(|directory| uri_path(directory.as_ref()))
            .chain(self.roots.take().into_iter().flatten())
            .collect::<Vec<_>>();
        let mut seen = HashSet::with_capacity(roots.len());
        roots.retain(|root| seen.insert(root.clone()));
        self.roots = Some(roots);
        self.local_cache.get_mut().clear();
    }

    /// Removes the supplied URI paths. Unconfigured or absent roots are harmless.
    pub fn remove(&mut self, directories: impl IntoIterator<Item = impl AsRef<str>>) {
        let Some(roots) = self.roots.as_mut() else {
            return;
        };
        let removed = directories
            .into_iter()
            .map(|directory| uri_path(directory.as_ref()))
            .collect::<HashSet<_>>();
        roots.retain(|root| !removed.contains(root));
        self.local_cache.get_mut().clear();
    }

    /// Makes the configured project root set explicitly empty. This differs
    /// from a never-configured inspector's default framework-source heuristic.
    pub fn reset(&mut self) {
        self.roots = Some(Vec::new());
        self.local_cache.get_mut().clear();
    }

    /// Classifies the widget's own recorded call site. Widgets without
    /// source tracking never inherit a source from a parent or a child.
    #[must_use]
    pub fn is_widget_local(&self, widget: &crate::Widget) -> bool {
        #[cfg(feature = "devtools")]
        {
            if self.roots.is_none() && widget.inspector_source_is_framework() {
                return false;
            }
            widget
                .inspector_source()
                .is_some_and(|source| self.is_local(source.file()))
        }
        #[cfg(not(feature = "devtools"))]
        {
            let _ = widget;
            false
        }
    }

    /// Classifies a source URI supplied by the embedder, without pulling or
    /// retaining any widget. Before configuration, framework sources are
    /// identified by the pinned Flutter heuristic.
    #[must_use]
    pub fn is_local(&self, source: &str) -> bool {
        let mut cache = self.local_cache.borrow_mut();
        if let Some(&value) = cache.get(source) {
            return value;
        }
        let path = uri_path(source);
        let local = self.roots.as_ref().map_or_else(
            || !path.contains("packages/flutter/"),
            |roots| roots.iter().any(|root| path.starts_with(root)),
        );
        // Inspecting arbitrary source locations should not grow a second
        // unbounded cache while the application is running.
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(source.to_owned(), local);
        local
    }
}

fn uri_path(reference: &str) -> String {
    let before_query = reference.split(['?', '#']).next().unwrap_or_default();
    let (scheme, remainder) = before_query
        .split_once(':')
        .filter(|(scheme, _)| is_uri_scheme(scheme))
        .map_or(("", before_query), |parts| parts);
    let path = if remainder.contains('\\') {
        Cow::Owned(remainder.replace('\\', "/"))
    } else {
        Cow::Borrowed(remainder)
    };
    let path = path.strip_prefix("//").map_or(path.as_ref(), |authority| {
        authority.find('/').map_or("", |index| &authority[index..])
    });
    let mut encoded = normalize_percent_escapes(path, |byte| {
        !(byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
                    | b'/'
            ))
    });
    if scheme.eq_ignore_ascii_case("file") && !encoded.starts_with('/') {
        encoded.insert(0, '/');
    }
    remove_dot_segments(encoded)
}

fn is_uri_scheme(scheme: &str) -> bool {
    let mut bytes = scheme.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

fn remove_dot_segments(path: String) -> String {
    if !path.split('/').any(|part| matches!(part, "." | "..")) {
        return path;
    }
    let absolute = path.starts_with('/');
    let parts = path.strip_prefix('/').unwrap_or(&path);
    let mut stack = Vec::new();
    let mut parts = parts.split('/').peekable();
    while let Some(part) = parts.next() {
        let at_end = parts.peek().is_none();
        match part {
            "." => {}
            ".." => {
                if stack.last().is_some_and(|&previous| previous != "..") {
                    stack.pop();
                } else if !absolute {
                    stack.push("..");
                }
            }
            _ => {
                stack.push(part);
                continue;
            }
        }
        if at_end {
            stack.push("");
        }
    }
    if absolute {
        format!("/{}", stack.join("/"))
    } else if stack == [""] {
        "./".into()
    } else {
        stack.join("/")
    }
}

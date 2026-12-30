//! Where the application wrote a widget, for diagnostics and DevTools.
//!
//! Debug builds record the line of every widget. `track_caller` carries it
//! from the application's own `.into()` or constructor call. A widget that
//! framework code converts on its own keeps no line: a path into Incular's
//! sources tells an application nothing.

use std::panic::Location;
#[cfg(any(debug_assertions, feature = "devtools"))]
use std::rc::Rc;

use super::Widget;

/// The application line that wrote a widget. Recorded in debug builds only;
/// release builds hold nothing. Never takes part in equality.
#[derive(Clone, Copy, Default)]
pub struct CreationSite {
    #[cfg(debug_assertions)]
    location: Option<&'static Location<'static>>,
}

impl CreationSite {
    /// The line that called the enclosing `track_caller` function.
    #[inline]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub const fn here() -> Self {
        Self {
            #[cfg(debug_assertions)]
            location: Some(Location::caller()),
        }
    }
}

impl PartialEq for CreationSite {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for CreationSite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[cfg(debug_assertions)]
        if let Some(location) = self.location {
            return write!(f, "{location}");
        }
        f.write_str("CreationSite")
    }
}

/// The path up to Incular's own crates, which are published and checked out
/// side by side. None when this crate is built on its own, as `cargo package`
/// does: its paths are then relative to itself.
#[cfg(any(debug_assertions, feature = "devtools"))]
const fn crates_directory(own_file: &'static str) -> Option<&'static str> {
    const OWN: &[u8] = b"incular-widgets";
    let path = own_file.as_bytes();
    // The last match: a checkout can have the same name.
    let mut start = path.len();
    while start > 0 {
        start -= 1;
        let mut matched = 0;
        while matched < OWN.len()
            && start + matched < path.len()
            && path[start + matched] == OWN[matched]
        {
            matched += 1;
        }
        if matched == OWN.len() {
            return Some(own_file.split_at(start).0);
        }
    }
    None
}

/// Whether `file` is no application's: the standard library's, or that of
/// one of Incular's own crates.
#[cfg(any(debug_assertions, feature = "devtools"))]
fn is_framework_file(file: &str) -> bool {
    const CRATES: Option<&str> = crates_directory(file!());
    // `.map(Into::into)` calls through a function pointer, whose caller is
    // the standard library. Its sources are local with `rust-src`, and
    // Windows then mixes both separators.
    let is_std = |file: &str| {
        file.starts_with("/rustc/")
            || file
                .split_once("rustlib")
                .is_some_and(|(_, rest)| rest.replace('\\', "/").starts_with("/src/rust/library/"))
    };
    if is_std(file) {
        return true;
    }
    let Some(crates) = CRATES else {
        return file.starts_with("src");
    };
    let Some(rest) = file.strip_prefix(crates) else {
        return false;
    };
    let mut parts = rest.split(['/', '\\']);
    parts.next().is_some_and(|name| name.starts_with("incular")) && parts.next() == Some("src")
}

// Release builds pay nothing for it.
#[cfg(not(debug_assertions))]
const _: () = assert!(size_of::<CreationSite>() == 0);

impl Widget {
    /// Uses the line of the widget's own constructor, which is closer to the
    /// widget than that of its `.into()`.
    #[inline]
    #[must_use]
    pub(crate) fn created_at(self, site: CreationSite) -> Self {
        #[cfg(debug_assertions)]
        if let Some(location) = site.location
            && !is_framework_file(location.file())
        {
            let mut widget = self;
            widget.set_inspector_source(Some(location), false);
            return widget;
        }
        let _ = site;
        self
    }

    /// Uses the line of the call that took this child, unless the child has
    /// one of its own.
    #[inline]
    #[must_use]
    pub(crate) fn created_within(self, site: CreationSite) -> Self {
        #[cfg(debug_assertions)]
        if self.inspector_source().is_none() {
            return self.created_at(site);
        }
        let _ = site;
        self
    }

    /// Names the widget the application wrote, and its line, for one that
    /// lowers to a shared kind.
    #[inline]
    #[must_use]
    pub(crate) fn written_as(self, name: &'static str, site: CreationSite) -> Self {
        #[cfg(debug_assertions)]
        {
            let mut widget = self.created_within(site);
            Rc::make_mut(&mut widget.node).written_as = Some(name);
            widget
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = (name, site);
            self
        }
    }

    /// The widget's name as the application knows it.
    pub(in crate::tree) fn written_name(&self) -> &'static str {
        #[cfg(debug_assertions)]
        if let Some(name) = self.node.written_as {
            return name;
        }
        match self.ancestry_diagnostic_name() {
            // Several scroll views lower to it, and release builds do not
            // record which.
            "SliverViewport" => "scroll view",
            name => name,
        }
    }

    /// Records the Rust call site for this widget in DevTools. Debug builds
    /// do so by themselves; this is for a release build with DevTools, or to
    /// name another line. It does not change widget identity or layout.
    #[must_use]
    #[track_caller]
    pub fn track_inspector_source(self) -> Self {
        self.track_creation_site(false)
    }

    /// Marks the actual source of a framework-created implementation node;
    /// this is not the call site of the public composition or its child.
    #[inline]
    #[track_caller]
    pub(crate) fn track_framework_inspector_source(self) -> Self {
        self.track_creation_site(true)
    }

    #[inline]
    #[track_caller]
    fn track_creation_site(self, framework: bool) -> Self {
        #[cfg(any(debug_assertions, feature = "devtools"))]
        {
            let mut widget = self;
            widget.set_inspector_source(Some(Location::caller()), framework);
            widget
        }
        #[cfg(not(any(debug_assertions, feature = "devtools")))]
        {
            let _ = framework;
            self
        }
    }

    /// The application line that wrote this widget, if this build knows it.
    pub(in crate::tree) fn creation_line(&self) -> Option<&'static Location<'static>> {
        #[cfg(any(debug_assertions, feature = "devtools"))]
        {
            self.inspector_source()
        }
        #[cfg(not(any(debug_assertions, feature = "devtools")))]
        {
            None
        }
    }

    /// The application line that wrote this widget, or the framework line
    /// that was tracked on purpose.
    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(crate) fn inspector_source(&self) -> Option<&'static Location<'static>> {
        self.node.inspector_source.filter(|source| {
            self.node.inspector_source_is_framework || !is_framework_file(source.file())
        })
    }

    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(crate) fn inspector_source_is_framework(&self) -> bool {
        self.node.inspector_source_is_framework
    }

    /// Whether both widgets report the same line.
    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(in crate::tree) fn same_inspector_source(&self, other: &Self) -> bool {
        self.inspector_source_is_framework() == other.inspector_source_is_framework()
            && (self.node.inspector_source == other.node.inspector_source
                || self.inspector_source() == other.inspector_source())
    }

    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(in crate::tree) fn set_inspector_source(
        &mut self,
        location: Option<&'static Location<'static>>,
        framework: bool,
    ) {
        if self.node.inspector_source != location
            || self.inspector_source_is_framework() != framework
        {
            let node = Rc::make_mut(&mut self.node);
            node.inspector_source = location;
            node.inspector_source_is_framework = framework;
        }
    }

    /// Takes over the line of an equal widget that was written elsewhere.
    #[cfg(any(debug_assertions, feature = "devtools"))]
    pub(in crate::tree) fn copy_inspector_source(&mut self, other: &Self) {
        if !self.same_inspector_source(other) {
            self.set_inspector_source(
                other.node.inspector_source,
                other.inspector_source_is_framework(),
            );
        }
    }
}

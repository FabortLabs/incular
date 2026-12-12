//! Design-system-neutral host for a snapshot of programmatically discovered previews.

use std::rc::Rc;

use incular_config::MainAxisSize;
use incular_core::{Color, ValueNotifier};
use incular_semantics::Role;

use super::Preview;
use crate::tree::Key;
use crate::{Column, ExcludeSemantics, GestureDetector, HitTestBehavior, Semantics, Text, Widget};

/// A rendered widget and the preview metadata that configures its embedding.
#[derive(Clone)]
pub struct PreviewGalleryEntry {
    pub preview: Preview,
    pub child: Widget,
}

impl PreviewGalleryEntry {
    #[must_use]
    pub fn new(preview: Preview, child: impl Into<Widget>) -> Self {
        Self {
            preview,
            child: child.into(),
        }
    }
}

type OpenDocumentation = Rc<dyn Fn(&str)>;

fn chrome_label(text: &str, color: Option<Color>) -> Text {
    let label = Text::new(text);
    match color {
        Some(color) => label.color(color),
        None => label,
    }
}

/// Groups the current preview snapshot or shows documentation if it is empty.
/// A hot-reload host supplies a new snapshot; this widget does not open a server
/// or perform source discovery. The documentation opener belongs to the host.
#[derive(Clone)]
pub struct PreviewGallery {
    entries: Vec<(Option<Key>, PreviewGalleryEntry)>,
    documentation_url: Rc<str>,
    chrome_text_color: Option<Color>,
    on_open_documentation: Option<OpenDocumentation>,
    inspector_mode: Option<ValueNotifier<bool>>,
}

impl PreviewGallery {
    #[must_use]
    pub fn new(
        entries: impl IntoIterator<Item = PreviewGalleryEntry>,
        documentation_url: impl Into<Rc<str>>,
    ) -> Self {
        Self {
            entries: entries.into_iter().map(|entry| (None, entry)).collect(),
            documentation_url: documentation_url.into(),
            chrome_text_color: None,
            on_open_documentation: None,
            inspector_mode: None,
        }
    }

    /// Builds a filterable snapshot. Keep each key stable across snapshots so a
    /// visible preview retains its mounted subtree when its neighbors change.
    #[must_use]
    pub fn new_keyed<K: Into<Key>>(
        entries: impl IntoIterator<Item = (K, PreviewGalleryEntry)>,
        documentation_url: impl Into<Rc<str>>,
    ) -> Self {
        Self {
            entries: entries
                .into_iter()
                .map(|(key, entry)| (Some(key.into()), entry))
                .collect(),
            documentation_url: documentation_url.into(),
            chrome_text_color: None,
            on_open_documentation: None,
            inspector_mode: None,
        }
    }

    /// Sets the host's label color without changing the previewed widgets'
    /// inherited text style.
    #[must_use]
    pub fn chrome_text_color(mut self, color: Color) -> Self {
        self.chrome_text_color = Some(color);
        self
    }

    #[must_use]
    pub fn on_open_documentation(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_open_documentation = Some(Rc::new(callback));
        self
    }

    /// Installs preview-local picker scopes only while the inspector is in
    /// selection mode. This does not make gallery chrome selectable.
    #[must_use]
    pub fn inspector_mode(mut self, enabled: ValueNotifier<bool>) -> Self {
        self.inspector_mode = Some(enabled);
        self
    }

    fn documentation(self) -> Widget {
        let url = self.documentation_url;
        let label = chrome_label(url.as_ref(), self.chrome_text_color);
        let link = if let Some(open) = self.on_open_documentation {
            let gesture_url = url.clone();
            let gesture_open = open.clone();
            let action_url = url.clone();
            Semantics::new(
                GestureDetector::new(label)
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || gesture_open(&gesture_url)),
            )
            .on_tap(move || open(&action_url))
        } else {
            Semantics::new(label)
        };
        Column::new([
            Widget::from(chrome_label("No previews detected", self.chrome_text_color)),
            chrome_label(
                "Read more about getting started with widget previews at:",
                self.chrome_text_color,
            )
            .into(),
            link.role(Role::Link)
                .label(url.as_ref())
                .link_url(url.as_ref())
                .into(),
        ])
        .main_axis_size(MainAxisSize::Min)
        .into()
    }
}

impl From<PreviewGallery> for Widget {
    fn from(gallery: PreviewGallery) -> Self {
        if gallery.entries.is_empty() {
            return gallery.documentation();
        }
        let mut groups = Vec::<(String, Vec<Widget>)>::new();
        for (key, entry) in gallery.entries {
            let name = entry.preview.group();
            let index = groups
                .iter()
                .position(|(group, _)| group == name)
                .unwrap_or_else(|| {
                    groups.push((name.to_owned(), Vec::new()));
                    groups.len() - 1
                });
            let child = super::contain_layout(entry.preview.compose(entry.child));
            let child = match &gallery.inspector_mode {
                Some(mode) => super::inspector::inspectable_preview(child, mode.clone()),
                None => child,
            };
            let child = if let Some(title) = entry.preview.name() {
                Column::new([
                    Widget::from(chrome_label(title, gallery.chrome_text_color)),
                    child,
                ])
                .main_axis_size(MainAxisSize::Min)
                .into()
            } else {
                child
            };
            groups[index].1.push(match key {
                Some(key) => child.with_key(key),
                None => child,
            });
        }
        Column::new(groups.into_iter().map(|(label, children)| {
            let title =
                ExcludeSemantics::new(chrome_label(label.as_str(), gallery.chrome_text_color));
            let content = std::iter::once(Widget::from(title)).chain(children);
            Widget::from(
                Semantics::new(Column::new(content).main_axis_size(MainAxisSize::Min))
                    .container(true)
                    .explicit_child_nodes(true)
                    .role(Role::Group)
                    .label(label.as_str()),
            )
            .with_key(label.as_str())
        }))
        .main_axis_size(MainAxisSize::Min)
        .into()
    }
}

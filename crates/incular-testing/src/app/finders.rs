//! Visible finders, with an explicit choice for duplicate matches.
use super::{Offset, Rect, TestApp};
use incular_config::ContentSensitivity;
use incular_semantics::{Role, SemanticActionKind};
use incular_widgets::internal::{Key, WidgetTree};
use std::collections::BTreeSet;

/// A visible test target. Semantic matches use traversal order; key matches
/// use retained element preorder. Without nth, exactly one best match must exist.
#[derive(Clone)]
pub struct Finder {
    query: Query,
    nth: Option<usize>,
}
#[derive(Clone)]
enum Query {
    Label(String),
    Part(String),
    Key(Key),
    Role(Role),
}
impl Finder {
    /// An exact label, semantic label part, or editable placeholder.
    #[must_use]
    pub fn text(label: impl Into<String>) -> Self {
        Self {
            query: Query::Label(label.into()),
            nth: None,
        }
    }
    /// A case-sensitive substring of a semantic label or placeholder.
    #[must_use]
    pub fn contains_text(text: impl Into<String>) -> Self {
        let text = text.into();
        assert!(
            !text.is_empty(),
            "a partial text finder needs nonempty text"
        );
        Self {
            query: Query::Part(text),
            nth: None,
        }
    }
    /// A mounted widget with this key and visible paint geometry.
    #[must_use]
    pub fn key(key: impl Into<Key>) -> Self {
        Self {
            query: Query::Key(key.into()),
            nth: None,
        }
    }
    /// A visible semantic role.
    #[must_use]
    pub const fn role(role: Role) -> Self {
        Self {
            query: Query::Role(role),
            nth: None,
        }
    }
    /// Selects one best-ranked match by zero-based index in traversal order.
    #[must_use]
    pub const fn nth(mut self, index: usize) -> Self {
        self.nth = Some(index);
        self
    }
}
impl From<&str> for Finder {
    fn from(value: &str) -> Self {
        Self::text(value)
    }
}
impl From<String> for Finder {
    fn from(value: String) -> Self {
        Self::text(value)
    }
}
impl From<&String> for Finder {
    fn from(value: &String) -> Self {
        Self::text(value)
    }
}
impl From<&Finder> for Finder {
    fn from(value: &Finder) -> Self {
        value.clone()
    }
}

fn matches(tree: &WidgetTree, finder: &Finder, viewport: Rect) -> Vec<Rect> {
    if let Query::Key(key) = &finder.query {
        let mut result = Vec::new();
        let mut pending: Vec<_> = tree.root().into_iter().collect();
        while let Some(id) = pending.pop() {
            if tree.element_widget(id).and_then(|widget| widget.key()) == Some(key)
                && let Some(bounds) = tree.test_visible_bounds(id, viewport)
            {
                result.push(bounds);
            }
            if let Some(children) = tree.children(id) {
                pending.extend(children.iter().rev().copied());
            }
        }
        return result;
    }
    // Match the established Simulation ranking: whole label beats a merged
    // part, and an action target beats a static semantic child.
    let mut ranks: [Vec<Rect>; 4] = std::array::from_fn(|_| Vec::new());
    let semantics = tree.semantics();
    let mut pending: Vec<_> = semantics.roots().iter().rev().copied().collect();
    while let Some(id) = pending.pop() {
        let Some(node) = semantics.node(id) else {
            continue;
        };
        if node.state.hidden {
            continue;
        }
        pending.extend(node.children.iter().rev().copied());
        if !node.state.enabled && node.state.has_enabled_state {
            continue;
        }
        let element = tree.element_for_semantic_node(id);
        let own = node.label.as_deref().unwrap_or_default();
        let placeholder = element.and_then(|element| tree.text_field_placeholder(element));
        let (whole, part) = match &finder.query {
            Query::Label(label) => {
                let whole = own == label || placeholder == Some(label.as_str());
                (whole, own.split('\n').find(|part| *part == label))
            }
            Query::Part(text) => {
                let whole = own == text || placeholder.is_some_and(|p| p.contains(text));
                (whole, own.split('\n').find(|part| part.contains(text)))
            }
            Query::Role(role) => (node.role == *role, None),
            Query::Key(_) => unreachable!(),
        };
        if !whole && part.is_none() {
            continue;
        }
        let activates = node.actions.contains(&SemanticActionKind::Activate);
        let rank = if matches!(finder.query, Query::Role(_)) {
            0
        } else {
            usize::from(!activates) + 2 * usize::from(!whole)
        };
        // For merged labels target the corresponding text rather than the
        // center of an unrelated, much larger semantic container.
        let bounds = element
            .and_then(|element| {
                let parent_visible = tree.test_visible_bounds(element, viewport)?;
                let text = if !whole || node.role == Role::GenericContainer {
                    part.and_then(|part| tree.text_bounds_within(element, part))
                } else {
                    None
                };
                text.unwrap_or(node.bounds).intersection(parent_visible)
            })
            .or_else(|| {
                element
                    .is_none()
                    .then(|| node.bounds.intersection(viewport))
                    .flatten()
            });
        if let Some(bounds) = bounds.filter(|r| r.size.width > 0. && r.size.height > 0.) {
            ranks[rank].push(bounds);
        }
    }
    ranks
        .into_iter()
        .find(|rank| !rank.is_empty())
        .unwrap_or_default()
}

fn private(tree: &WidgetTree) -> bool {
    tree.content_sensitivity() != ContentSensitivity::NotSensitive
        || tree.semantics().iter().any(|(_, node)| node.state.obscured)
}

fn describe(finder: &Finder, tree: &WidgetTree) -> String {
    if private(tree) {
        return "target (text and keys redacted in a private view)".into();
    }
    match &finder.query {
        Query::Label(label) => format!("label {label:?}"),
        Query::Part(text) => format!("text containing {text:?}"),
        Query::Key(key) => format!("key {key:?}"),
        Query::Role(role) => format!("role {role:?}"),
    }
}

impl TestApp {
    /// Where a visible target is in logical pixels. Fails on no match or
    /// ambiguity unless Finder::nth selects one.
    #[track_caller]
    pub fn find(&mut self, finder: impl Into<Finder>) -> Rect {
        let finder = finder.into();
        let result = self.inside(|app| {
            app.ready_for_query();
            let viewport = Rect::from_origin_size(Offset::ZERO, app.window_size);
            app.runtime(|runtime| {
                let tree = runtime.tree();
                let choices = matches(tree, &finder, viewport);
                let count = choices.len();
                if let Some(index) = finder.nth {
                    return choices.get(index).copied().ok_or_else(|| format!("{}: index {index} is out of range for {count} visible matches", describe(&finder, tree)));
                }
                match choices.as_slice() {
                    [bounds] => Ok(*bounds),
                    [] => {
                        if private(tree) {
                            return Err(format!("nothing visible matches {}", describe(&finder, tree)));
                        }
                        let labels: BTreeSet<_> = tree.semantics().iter()
                            .filter(|(_, node)| !node.state.hidden && !node.state.obscured)
                            .filter_map(|(_, node)| node.label.as_deref())
                            .filter(|label| !label.trim().is_empty()).collect();
                        Err(format!("nothing visible matches {}; the labels are {labels:?}", describe(&finder, tree)))
                    }
                    _ => Err(format!("ambiguous {}: {count} visible matches; select Finder::nth(index) or a unique key", describe(&finder, tree))),
                }
            })
        });
        result.unwrap_or_else(|error| panic!("{error}"))
    }

    /// Whether a unique visible match exists. As with find, ambiguous labels
    /// fail loudly; use nth to select an explicit match.
    #[track_caller]
    pub fn shows(&mut self, finder: impl Into<Finder>) -> bool {
        let finder = finder.into();
        self.inside(|app| {
            app.ready_for_query();
            let viewport = Rect::from_origin_size(Offset::ZERO, app.window_size);
            app.runtime(|runtime| {
                let tree = runtime.tree();
                let found = matches(tree, &finder, viewport);
                assert!(
                    finder.nth.is_some() || found.len() <= 1,
                    "ambiguous {}: {} visible matches; select Finder::nth(index) or a unique key",
                    describe(&finder, tree),
                    found.len()
                );
                finder
                    .nth
                    .map_or(!found.is_empty(), |index| index < found.len())
            })
        })
    }
}

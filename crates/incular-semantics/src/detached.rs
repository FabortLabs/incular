//! Standalone semantics diagnostics before a native tree owns the nodes.

use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, IdGenerator, Rect, Transform,
};

use crate::{AttributedString, SemanticNode};

/// Text that will be copied into an ownerless semantics node. Each plain
/// setter replaces the corresponding attributed value, not the other fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SemanticsConfiguration {
    label: AttributedString,
    value: AttributedString,
    hint: AttributedString,
}

macro_rules! semantic_string {
    ($field:ident, $read:ident, $write:ident, $attributed:ident, $write_attributed:ident) => {
        #[must_use]
        pub fn $read(&self) -> &str {
            self.$field.as_str()
        }

        pub fn $write(&mut self, value: impl Into<String>) {
            self.$field = AttributedString::new(value);
        }

        #[must_use]
        pub fn $attributed(&self) -> &AttributedString {
            &self.$field
        }

        pub fn $write_attributed(&mut self, value: AttributedString) {
            self.$field = value;
        }
    };
}

impl SemanticsConfiguration {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    semantic_string!(
        label,
        label,
        set_label,
        attributed_label,
        set_attributed_label
    );
    semantic_string!(
        value,
        value,
        set_value,
        attributed_value,
        set_attributed_value
    );
    semantic_string!(hint, hint, set_hint, attributed_hint, set_attributed_hint);

    /// Copies these three strings to a portable node. Unrelated state,
    /// including increment/decrement value attributes, remains unchanged.
    pub fn apply_to_node(&self, node: &mut SemanticNode) {
        use std::sync::Arc;

        let text = |value: &str| (!value.is_empty()).then(|| value.to_owned());
        node.label = text(self.label());
        node.value = text(self.value());
        node.description = text(self.hint());
        let fields_have_spans = [&self.label, &self.value, &self.hint]
            .iter()
            .any(|field| !field.attributes().is_empty());
        if fields_have_spans || node.state.text_attributes.is_some() {
            let attributes = node.state.text_attributes.get_or_insert_with(Arc::default);
            let attributes = Arc::make_mut(attributes);
            attributes.label.clear();
            attributes.label.extend_from_slice(self.label.attributes());
            attributes.value.clear();
            attributes.value.extend_from_slice(self.value.attributes());
            attributes.hint.clear();
            attributes.hint.extend_from_slice(self.hint.attributes());
            if attributes.is_empty() {
                node.state.text_attributes = None;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DetachedSemanticId {
    draft: u64,
    slot: usize,
}

/// Local geometry and a snapshot of all text on an ownerless node.
#[derive(Clone, Debug)]
pub struct DetachedSemanticNode {
    pub bounds: Rect,
    pub transform: Option<Transform>,
    configuration: Option<SemanticsConfiguration>,
    children: Vec<DetachedSemanticId>,
}

impl DetachedSemanticNode {
    #[must_use]
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            transform: None,
            configuration: None,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_configuration(mut self, configuration: &SemanticsConfiguration) -> Self {
        self.configuration = Some(configuration.clone());
        self
    }

    #[must_use]
    pub fn with_children(mut self, children: impl IntoIterator<Item = DetachedSemanticId>) -> Self {
        self.children = children.into_iter().collect();
        self
    }

    /// The original local rectangle and, when supplied, the affine matrix
    /// expressed in the same 4x4 layout as a Flutter semantics update.
    #[must_use]
    pub fn local_geometry_description(&self) -> String {
        let mut result = format_bounds(self.bounds);
        if let Some(transform) = self.transform {
            use std::fmt::Write;

            let [a, b, c, d, x, y] = transform.coefficients();
            let _ = write!(
                result,
                ", [{a:.1},{c:.1},0.0,{x:.1}; {b:.1},{d:.1},0.0,{y:.1}; 0.0,0.0,1.0,0.0; 0.0,0.0,0.0,1.0]"
            );
        }
        result
    }
}

static NEXT_DRAFT: IdGenerator = IdGenerator::new();

/// A draft accessibility tree for diagnostics before platform publication.
/// This preserves optional local transforms, without enlarging every live
/// semantic node or creating a native accessibility owner.
pub struct DetachedSemantics {
    draft: u64,
    nodes: Vec<DraftEntry>,
}

struct DraftEntry {
    node: DetachedSemanticNode,
    has_parent: bool,
}

impl Default for DetachedSemantics {
    fn default() -> Self {
        Self::new()
    }
}

impl DetachedSemantics {
    #[must_use]
    pub fn new() -> Self {
        Self {
            draft: NEXT_DRAFT.next(),
            nodes: Vec::new(),
        }
    }

    /// Inserts a snapshot and assigns its local diagnostic ID. Children
    /// must already be in this draft, which also rules out cycles.
    pub fn insert(&mut self, node: DetachedSemanticNode) -> Option<DetachedSemanticId> {
        let mut seen = std::collections::HashSet::new();
        if node
            .children
            .iter()
            .any(|id| self.entry(*id).is_none_or(|entry| entry.has_parent) || !seen.insert(*id))
        {
            return None;
        }
        let id = DetachedSemanticId {
            draft: self.draft,
            slot: self.nodes.len(),
        };
        for child in &node.children {
            self.nodes[child.slot].has_parent = true;
        }
        self.nodes.push(DraftEntry {
            node,
            has_parent: false,
        });
        Some(id)
    }

    #[must_use]
    pub fn node(&self, id: DetachedSemanticId) -> Option<&DetachedSemanticNode> {
        self.entry(id).map(|entry| &entry.node)
    }

    fn entry(&self, id: DetachedSemanticId) -> Option<&DraftEntry> {
        if id.draft != self.draft {
            return None;
        }
        self.nodes.get(id.slot)
    }

    /// Returns the single-line description, including independent string
    /// diagnostics and an explicit ownerless marker.
    #[must_use]
    pub fn describe(&self, id: DetachedSemanticId) -> Option<String> {
        let node = self.node(id)?;
        Some(format!(
            "SemanticsNode#{}({})",
            id.slot + 1,
            Self::properties(node).join(", ")
        ))
    }

    /// Dumps the actual draft subtree without needing a platform owner or
    /// a transform. Deep independent drafts are truncated at 256 levels.
    #[must_use]
    pub fn to_string_deep(&self, id: DetachedSemanticId) -> Option<String> {
        self.node(id)?;
        let mut remaining = 4096;
        Some(
            self.diagnostics(id, 0, &mut remaining)
                .to_string_deep(DiagnosticLevel::Info),
        )
    }

    fn diagnostics(
        &self,
        id: DetachedSemanticId,
        depth: usize,
        remaining: &mut usize,
    ) -> DiagnosticsNode {
        if depth == 256 || *remaining == 0 {
            return DiagnosticsNode::new("… (detached semantics truncated)", "SemanticsNode");
        }
        *remaining -= 1;
        let node = &self.nodes[id.slot].node;
        let properties = Self::properties(node)
            .into_iter()
            .map(|text| DiagnosticsNode::property(&DiagnosticsProperty::message(text)))
            .collect();
        let mut children = Vec::new();
        for id in &node.children {
            children.push(self.diagnostics(*id, depth + 1, remaining));
            if *remaining == 0 {
                children.push(DiagnosticsNode::new(
                    "… (detached semantics truncated)",
                    "SemanticsNode",
                ));
                break;
            }
        }
        DiagnosticsNode::new(format!("SemanticsNode#{}", id.slot + 1), "SemanticsNode")
            .with_properties(properties)
            .with_children(children)
    }

    fn properties(node: &DetachedSemanticNode) -> Vec<String> {
        let bounds = node.bounds;
        let mut result = Vec::new();
        if bounds.origin != incular_core::Offset::ZERO
            || bounds.size != incular_core::Size::ZERO
            || node.transform.is_some()
            || node.configuration.is_some()
            || !node.children.is_empty()
        {
            result.push("STALE".into());
            result.push("owner: null".into());
        }
        let geometry = match node.transform {
            None => format_bounds(bounds),
            Some(transform) if transform.is_translation() => {
                format_bounds(transform.transform_rect_bbox(bounds))
            }
            Some(transform) => {
                let [a, b, c, d, x, y] = transform.coefficients();
                if a > 0. && a == d && b == 0. && c == 0. && x == 0. && y == 0. {
                    format!("{} scaled by {a:.1}x", format_bounds(bounds))
                } else {
                    format!(
                        "{} transformed by {:?}",
                        format_bounds(bounds),
                        transform.coefficients()
                    )
                }
            }
        };
        result.push(geometry);
        if bounds.size.width <= 0. || bounds.size.height <= 0. {
            result.push("invisible".into());
        }
        if let Some(config) = node.configuration.as_ref() {
            for (name, field) in [
                ("label", config.attributed_label()),
                ("value", config.attributed_value()),
                ("hint", config.attributed_hint()),
            ] {
                if !field.as_str().is_empty() {
                    result.push(format!("{name}: {}", field.diagnostic_value()));
                }
            }
        }
        result
    }
}

fn format_bounds(bounds: Rect) -> String {
    format!(
        "Rect.fromLTRB({:.1}, {:.1}, {:.1}, {:.1})",
        bounds.origin.x,
        bounds.origin.y,
        bounds.origin.x + bounds.size.width,
        bounds.origin.y + bounds.size.height
    )
}

//! Standalone semantics diagnostics before a native tree owns the nodes.

use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsProperty, IdGenerator, Rect, Transform,
};

use crate::{AttributedString, SemanticActionKind, SemanticNode, SemanticState, TextDirection};
mod metadata;
use metadata::{DraftMetadata, actions, flags};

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
    metadata: Option<Box<DraftMetadata>>,
    children: Vec<DetachedSemanticId>,
}

impl DetachedSemanticNode {
    #[must_use]
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            transform: None,
            configuration: None,
            metadata: None,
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

    /// Preserves the actual portable flags and actions on a draft, without
    /// flattening its local geometry or reserving a native identity.
    #[must_use]
    pub fn with_semantic_state(
        mut self,
        state: SemanticState,
        actions: impl IntoIterator<Item = SemanticActionKind>,
        merge_descendants: bool,
    ) -> Self {
        self.metadata = Some(Box::new(DraftMetadata {
            state,
            actions: actions.into_iter().collect(),
            merge_descendants,
        }));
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
    parent: Option<DetachedSemanticId>,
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
        if node.children.iter().any(|id| {
            self.entry(*id).is_none_or(|entry| entry.parent.is_some()) || !seen.insert(*id)
        }) {
            return None;
        }
        let id = DetachedSemanticId {
            draft: self.draft,
            slot: self.nodes.len(),
        };
        for child in &node.children {
            self.nodes[child.slot].parent = Some(id);
        }
        self.nodes.push(DraftEntry { node, parent: None });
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

    /// Describes the payload separately from the tree diagnostics, retaining
    /// the local rectangle, affine matrix, actions, flags and configured text.
    #[must_use]
    pub fn data_description(&self, id: DetachedSemanticId) -> Option<String> {
        let node = self.node(id)?;
        let mut fields = vec![node.local_geometry_description()];
        if let Some(data) = node.metadata.as_deref() {
            let acts = actions(&data.actions).collect::<Vec<_>>();
            if !acts.is_empty() {
                fields.push(format!("actions: [{}]", acts.join(", ")));
            }
            let flags = flags(&data.state).collect::<Vec<_>>();
            if !flags.is_empty() {
                fields.push(format!("flags: [{}]", flags.join(", ")));
            }
        }
        append_text_fields(&mut fields, node);
        if let Some(direction) = node
            .metadata
            .as_deref()
            .and_then(|data| data.state.text_direction)
        {
            fields.push(format!("textDirection: {}", direction_name(direction)));
        }
        Some(format!("SemanticsData({})", fields.join(", ")))
    }

    /// Returns the single-line description, including independent string
    /// diagnostics and an explicit ownerless marker.
    #[must_use]
    pub fn describe(&self, id: DetachedSemanticId) -> Option<String> {
        self.node(id)?;
        Some(format!(
            "SemanticsNode#{}({})",
            id.slot + 1,
            self.properties(id, false).join(", ")
        ))
    }

    /// Dumps the actual draft subtree without needing a platform owner or
    /// a transform. Deep independent drafts are truncated at 256 levels.
    #[must_use]
    pub fn to_string_deep(&self, id: DetachedSemanticId) -> Option<String> {
        self.to_string_deep_with_level(id, DiagnosticLevel::Info)
    }

    /// Includes omitted defaults at the hidden diagnostic level. This just
    /// changes the report, not the portable state or its publication.
    #[must_use]
    pub fn to_string_deep_with_level(
        &self,
        id: DetachedSemanticId,
        minimum: DiagnosticLevel,
    ) -> Option<String> {
        self.node(id)?;
        let mut remaining = 4096;
        let hidden = minimum == DiagnosticLevel::Hidden;
        Some(
            self.diagnostics(id, 0, &mut remaining, hidden)
                .to_string_deep(minimum),
        )
    }

    fn diagnostics(
        &self,
        id: DetachedSemanticId,
        depth: usize,
        remaining: &mut usize,
        hidden: bool,
    ) -> DiagnosticsNode {
        if depth == 256 || *remaining == 0 {
            return DiagnosticsNode::new("… (detached semantics truncated)", "SemanticsNode");
        }
        *remaining -= 1;
        let node = &self.nodes[id.slot].node;
        let properties = self
            .properties(id, hidden)
            .into_iter()
            .map(|text| DiagnosticsNode::property(&DiagnosticsProperty::message(text)))
            .collect();
        let mut children = Vec::new();
        for id in &node.children {
            children.push(self.diagnostics(*id, depth + 1, remaining, hidden));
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

    fn properties(&self, id: DetachedSemanticId, hidden: bool) -> Vec<String> {
        let entry = &self.nodes[id.slot];
        let node = &entry.node;
        let bounds = node.bounds;
        let mut result = Vec::new();
        let stale = bounds.origin != incular_core::Offset::ZERO
            || bounds.size != incular_core::Size::ZERO
            || node.transform.is_some()
            || node.configuration.is_some()
            || node.metadata.is_some()
            || !node.children.is_empty()
            || entry.parent.is_some();
        if stale {
            result.push("STALE".into());
        }
        if hidden || stale {
            result.push("owner: null".into());
        }
        let defaults = SemanticState::default();
        let metadata = node.metadata.as_deref();
        let state = metadata.map_or(&defaults, |data| &data.state);
        let merge_descendants = metadata.is_some_and(|data| data.merge_descendants);
        if hidden {
            let mut parent = entry.parent;
            let mut merged = false;
            while let Some(id) = parent {
                let entry = &self.nodes[id.slot];
                if entry
                    .node
                    .metadata
                    .as_deref()
                    .is_some_and(|data| data.merge_descendants)
                {
                    merged = true;
                    break;
                }
                parent = entry.parent;
            }
            result.push(format!("isMergedIntoParent: {merged}"));
            result.push(format!(
                "mergeAllDescendantsIntoThisNode: {merge_descendants}"
            ));
        }
        if state.container && merge_descendants {
            result.push("merge boundary ⛔️".into());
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
        if !state.tags.is_empty() {
            let tags = state
                .tags
                .iter()
                .map(crate::SemanticsTag::name)
                .collect::<Vec<_>>();
            result.push(format!("tags: [{}]", tags.join(", ")));
        } else if hidden {
            result.push("tags: null".into());
        }
        let action_names = actions(metadata.map_or(&[], |data| &data.actions)).collect::<Vec<_>>();
        append_inventory(&mut result, "actions", &action_names, hidden);
        let custom_names: Vec<_> = state
            .custom_actions
            .iter()
            .filter_map(|id| {
                crate::CustomSemanticsAction::get_action(*id)?
                    .label()
                    .map(str::to_owned)
            })
            .collect();
        let custom: Vec<_> = custom_names.iter().map(String::as_str).collect();
        append_inventory(&mut result, "customActions", &custom, hidden);
        let flag_names = flags(state).collect::<Vec<_>>();
        append_inventory(&mut result, "flags", &flag_names, hidden);
        if bounds.size.width <= 0. || bounds.size.height <= 0. {
            result.push("invisible".into());
        }
        if hidden || state.hidden {
            result.push(format!("isHidden: {}", state.hidden));
        }
        append_quoted(
            &mut result,
            "identifier",
            state.identifier.as_deref(),
            hidden,
        );
        let links = state.traversal_links.as_deref();
        append_optional(
            &mut result,
            "traversalParentIdentifier",
            links.and_then(|links| links.parent_identifier.as_deref()),
            hidden,
        );
        append_optional(
            &mut result,
            "traversalChildIdentifier",
            links.and_then(|links| links.child_identifier.as_deref()),
            hidden,
        );
        append_attributed(
            &mut result,
            "label",
            node.configuration
                .as_ref()
                .map(SemanticsConfiguration::attributed_label),
            hidden,
        );
        append_attributed(
            &mut result,
            "value",
            node.configuration
                .as_ref()
                .map(SemanticsConfiguration::attributed_value),
            hidden,
        );
        append_quoted(
            &mut result,
            "increasedValue",
            state.increased_value.as_deref(),
            hidden,
        );
        append_quoted(
            &mut result,
            "decreasedValue",
            state.decreased_value.as_deref(),
            hidden,
        );
        append_attributed(
            &mut result,
            "hint",
            node.configuration
                .as_ref()
                .map(SemanticsConfiguration::attributed_hint),
            hidden,
        );
        append_quoted(&mut result, "tooltip", state.tooltip.as_deref(), hidden);
        append_optional(
            &mut result,
            "textDirection",
            state.text_direction.map(direction_name),
            hidden,
        );
        append_optional(
            &mut result,
            "sortKey",
            state.sort_key.as_ref().map(sort_key_description),
            hidden,
        );
        append_optional(
            &mut result,
            "platformViewId",
            state.platform_view_id,
            hidden,
        );
        append_optional(
            &mut result,
            "maxValueLength",
            state.max_value_length,
            hidden,
        );
        append_optional(
            &mut result,
            "currentValueLength",
            state.current_value_length,
            hidden,
        );
        append_optional(
            &mut result,
            "scrollChildren",
            state.scroll_metrics.and_then(|scroll| scroll.child_count),
            hidden,
        );
        append_optional(
            &mut result,
            "scrollIndex",
            state
                .scroll_metrics
                .and_then(|scroll| scroll.first_visible_index),
            hidden,
        );
        append_optional(
            &mut result,
            "scrollExtentMin",
            state.scroll_metrics.map(|scroll| scroll.minimum),
            hidden,
        );
        append_optional(
            &mut result,
            "scrollPosition",
            state.scroll_metrics.map(|scroll| scroll.offset),
            hidden,
        );
        append_optional(
            &mut result,
            "scrollExtentMax",
            state.scroll_metrics.map(|scroll| scroll.maximum),
            hidden,
        );
        append_optional(&mut result, "indexInParent", state.item_index, hidden);
        if hidden || state.heading_level.is_some() {
            result.push(format!(
                "headingLevel: {}",
                state.heading_level.unwrap_or(0)
            ));
        }
        append_optional(&mut result, "minValue", state.numeric_min, hidden);
        append_optional(&mut result, "maxValue", state.numeric_max, hidden);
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

fn append_text_fields(result: &mut Vec<String>, node: &DetachedSemanticNode) {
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
}

fn direction_name(direction: TextDirection) -> &'static str {
    match direction {
        TextDirection::Ltr => "ltr",
        TextDirection::Rtl => "rtl",
    }
}

fn append_inventory(result: &mut Vec<String>, name: &str, fields: &[&str], hidden: bool) {
    if !fields.is_empty() {
        result.push(format!("{name}: {}", fields.join(", ")));
    } else if hidden {
        result.push(format!("{name}: []"));
    }
}

fn append_optional<T: std::fmt::Display>(
    result: &mut Vec<String>,
    name: &str,
    field: Option<T>,
    hidden: bool,
) {
    if let Some(field) = field {
        result.push(format!("{name}: {field}"));
    } else if hidden {
        result.push(format!("{name}: null"));
    }
}

fn append_quoted(result: &mut Vec<String>, name: &str, field: Option<&str>, hidden: bool) {
    let field = field.unwrap_or("");
    if hidden || !field.is_empty() {
        result.push(format!("{name}: {field:?}"));
    }
}

fn append_attributed(
    result: &mut Vec<String>,
    name: &str,
    field: Option<&AttributedString>,
    hidden: bool,
) {
    if let Some(field) = field.filter(|field| !field.as_str().is_empty()) {
        result.push(format!("{name}: {}", field.diagnostic_value()));
    } else if hidden {
        result.push(format!("{name}: \"\""));
    }
}

fn sort_key_description(key: &crate::OrdinalSortKey) -> String {
    use std::hash::{Hash, Hasher};

    let mut hash = std::collections::hash_map::DefaultHasher::new();
    key.order.to_bits().hash(&mut hash);
    key.name.hash(&mut hash);
    let identifier = hash.finish() & 0xf_ffff;
    let name = key
        .name
        .as_deref()
        .map_or(String::new(), |name| format!(", name: {name}"));
    format!(
        "OrdinalSortKey#{identifier:05x}(order: {:.1}{name})",
        key.order
    )
}

//! Debug-only ownership checks for parent-data widgets represented by proxies.

use super::*;
use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParentDataFamily {
    Stack,
    Flex,
}

impl ParentDataFamily {
    fn writer(kind: &RenderKind) -> Option<Self> {
        match kind {
            RenderKind::Positioned { .. } => Some(Self::Stack),
            RenderKind::Flexible { .. } => Some(Self::Flex),
            _ => None,
        }
    }

    fn owner(kind: &RenderKind) -> Option<Self> {
        match kind {
            RenderKind::Stack { .. } | RenderKind::IndexedStack { .. } => Some(Self::Stack),
            RenderKind::Flex { .. } => Some(Self::Flex),
            _ => None,
        }
    }

    fn widget(self) -> &'static str {
        match self {
            Self::Stack => "Stack",
            Self::Flex => "Flex",
        }
    }

    fn data(self) -> &'static str {
        match self {
            Self::Stack => "StackParentData",
            Self::Flex => "FlexParentData",
        }
    }
}

fn writer_name(kind: &RenderKind) -> &'static str {
    match kind {
        RenderKind::Positioned { .. } => "Positioned",
        RenderKind::Flexible {
            is_expanded: true, ..
        } => "Expanded",
        RenderKind::Flexible { .. } => "Flexible",
        _ => unreachable!("only a rendered parent-data writer has a writer name"),
    }
}

fn describe_writer(kind: &RenderKind) -> String {
    match *kind {
        RenderKind::Positioned {
            left,
            top,
            right,
            bottom,
            width,
            height,
        } => {
            let fields = [
                ("left", left),
                ("top", top),
                ("right", right),
                ("bottom", bottom),
                ("width", width),
                ("height", height),
            ]
            .into_iter()
            .filter_map(|(label, value)| value.map(|value| format!("{label}: {value:?}")))
            .collect::<Vec<_>>();
            if fields.is_empty() {
                "Positioned".into()
            } else {
                format!("Positioned({})", fields.join(", "))
            }
        }
        RenderKind::Flexible { flex, .. } => format!("{}(flex: {flex})", writer_name(kind)),
        _ => unreachable!("only a rendered parent-data writer has a description"),
    }
}

fn diagnostic(description: String, ownership: String) -> TreeError {
    TreeError::LayoutDiagnostics(
        FlutterError::try_from_parts([
            ErrorDiagnostic::new("Incorrect use of ParentDataWidget.", DiagnosticLevel::Summary),
            ErrorDiagnostic::new(description, DiagnosticLevel::Info),
            ErrorDiagnostic::new(
                format!("The ownership chain for the RenderObject that received the parent data was:\n  {ownership}"),
                DiagnosticLevel::Info,
            ),
        ])
        .expect("parent-data diagnostics always start with exactly one summary"),
    )
}

impl WidgetTree {
    pub(super) fn validate_parent_data_owner(
        &self,
        id: RenderObjectId,
        node: &RenderNode,
    ) -> Result<(), TreeError> {
        let kind = node.object.kind();
        let Some(expected) = ParentDataFamily::writer(kind) else {
            return Ok(());
        };
        let (owner, competing) = self.parent_data_parents(node, expected);

        if let Some(other) = competing {
            let data = expected.data();
            let host = expected.widget();
            let first = describe_writer(kind);
            let second = describe_writer(other);
            return Err(diagnostic(
                format!(
                    "Competing ParentDataWidgets are providing parent data to the same RenderObject:\n\
                 - {first}, which writes ParentData of type {data}, (typically placed directly inside a {host} widget)\n\
                 - {second}, which writes ParentData of type {data}, (typically placed directly inside a {host} widget)\n\
                 A RenderObject can receive parent data from multiple ParentDataWidgets, but the Type of ParentData must be unique to prevent one overwriting another.\n\
                 Place the two writers under separate compatible ancestors if both are needed."
                ),
                self.parent_data_ownership_chain(id, node),
            ));
        }
        if owner.and_then(|(_, kind)| ParentDataFamily::owner(kind)) == Some(expected) {
            return Ok(());
        }

        let writer = writer_name(kind);
        let description = describe_writer(kind);
        let data = expected.data();
        let host = expected.widget();
        let incompatibility = match owner {
            Some((parent, kind)) => {
                let parent_type = self.parent_data_diagnostic_name(parent, kind);
                match ParentDataFamily::owner(kind) {
                    Some(actual) => format!(
                        "The ParentDataWidget {description} wants to apply ParentData of type {data} to a RenderObject, which has been set up to accept ParentData of incompatible type {}.\n\
                         The offending {writer} is currently placed inside a {parent_type} widget.",
                        actual.data(),
                    ),
                    None => format!(
                        "The ParentDataWidget {description} wants to apply ParentData of type {data}, but its {parent_type} widget ancestor does not accept it."
                    ),
                }
            }
            None => format!(
                "The ParentDataWidget {description} wants to apply ParentData of type {data}, but no render widget owns that layout."
            ),
        };
        Err(diagnostic(
            format!(
                "{incompatibility}\nTypically, {writer} widgets are placed directly inside {host} widgets."
            ),
            self.parent_data_ownership_chain(id, node),
        ))
    }

    /// The render object that lays out `node`, and another widget between
    /// them that sets the same parent data.
    fn parent_data_parents(
        &self,
        node: &RenderNode,
        expected: ParentDataFamily,
    ) -> (Option<(RenderObjectId, &RenderKind)>, Option<&RenderKind>) {
        let mut current = node.parent;
        let mut owner = None;
        let mut competing = None;
        // A stateless/stateful build edge or another parent-data writer
        // does not own layout. Stop at the first actual render owner.
        while let Some(parent) = current {
            let ancestor = self.render_live(parent, "parent-data ancestor remains live");
            let kind = ancestor.object.kind();
            if let Some(writer) = ParentDataFamily::writer(kind) {
                if writer == expected && competing.is_none() {
                    competing = Some(kind);
                }
            } else if !matches!(kind, RenderKind::LayoutId { .. })
                && !self.forwards_container_parent_data(parent)
            {
                owner = Some((parent, kind));
                break;
            }
            current = ancestor.parent;
        }
        (owner, competing)
    }

    /// The same finding in one line, with what to do about it.
    pub(in crate::tree) fn parent_data_problem(
        &self,
        id: RenderObjectId,
    ) -> Option<(String, String)> {
        let node = self.renders.get(id.0)?;
        let expected = ParentDataFamily::writer(node.object.kind())?;
        let name = writer_name(node.object.kind());
        let (owner, competing) = self.parent_data_parents(node, expected);
        if let Some(other) = competing {
            let other = writer_name(other);
            return Some((
                format!("it is inside another {other}, and only one of them can apply"),
                if name == other {
                    format!("remove one {name}")
                } else {
                    format!("remove the {name} or the {other}")
                },
            ));
        }
        let hosts = match expected {
            ParentDataFamily::Stack => "a Stack",
            ParentDataFamily::Flex => "a Row, Column or Flex",
        };
        let parent = owner.map_or_else(
            || "nothing".to_owned(),
            |(owner, _)| self.widget_site(owner).to_string(),
        );
        Some((
            format!("it only works directly inside {hosts}, but its parent is {parent}"),
            format!("move the {name} up so {hosts} is its parent, or remove it"),
        ))
    }

    fn parent_data_diagnostic_name(&self, id: RenderObjectId, kind: &RenderKind) -> &'static str {
        match kind {
            RenderKind::Positioned { .. } | RenderKind::Flexible { .. } => writer_name(kind),
            RenderKind::Flex { flex, .. } if flex.direction.is_horizontal() => "Row",
            RenderKind::Flex { .. } => "Column",
            _ => self
                .element_for_render(id)
                .and_then(|element| self.elements.get(element.0))
                .map_or("render object", |row| row.widget.ancestry_diagnostic_name()),
        }
    }

    fn parent_data_ownership_chain(&self, id: RenderObjectId, node: &RenderNode) -> String {
        let mut chain = Vec::new();
        if let Some(&child) = node.children.first() {
            let render = self.render_live(child, "parent-data target remains live");
            chain.push(self.parent_data_diagnostic_name(child, render.object.kind()));
        }
        let mut current = Some(id);
        while let Some(id) = current {
            if chain.len() == 10 {
                chain.push("⋯");
                break;
            }
            let render = self.render_live(id, "parent-data ancestor remains live");
            chain.push(self.parent_data_diagnostic_name(id, render.object.kind()));
            current = render.parent;
        }
        chain.join(" ← ")
    }
}

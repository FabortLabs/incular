use incular_core::{DiagnosticsNode, DiagnosticsProperty};
use incular_gestures::ShortcutBindingDiagnostic;

pub(super) type ShortcutInspection = (Option<usize>, Vec<ShortcutBindingDiagnostic>);
pub(super) type ReadBindings = dyn Fn() -> ShortcutInspection;

pub(super) fn properties(
    label: Option<&str>,
    snapshot: ShortcutInspection,
) -> Vec<DiagnosticsNode> {
    let (manager, bindings) = snapshot;
    let mut properties = Vec::with_capacity(1 + usize::from(manager.is_some()));
    if let Some(manager) = manager {
        let descriptors = bindings
            .iter()
            .map(|binding| {
                format!(
                    "{}#{:05x}(keys: {}): {}",
                    binding.activator_type,
                    binding.activator_id & 0xfffff,
                    binding.keys,
                    intent(binding),
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        properties.push(DiagnosticsNode::property(&DiagnosticsProperty::new(
            "manager",
            Some(format!(
                "ShortcutManager#{:05x}(shortcuts: {{{descriptors}}})",
                manager & 0xfffff
            )),
        )));
    }
    let description = label.map(str::to_owned).unwrap_or_else(|| {
        let descriptors = bindings
            .iter()
            .map(|binding| format!("{{{}}}: {}", binding.keys, intent(binding)))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{{descriptors}}}")
    });
    properties.push(DiagnosticsNode::property(&DiagnosticsProperty::new(
        "shortcuts",
        Some(description),
    )));
    properties
}

fn intent(binding: &ShortcutBindingDiagnostic) -> String {
    let name = binding
        .command_type
        .rsplit("::")
        .next()
        .unwrap_or(binding.command_type);
    let id = binding.command_id & 0xfffff;
    if let Some(directional) = binding
        .intent
        .downcast_command::<crate::DirectionalFocusIntent>()
    {
        let direction = format!("{:?}", directional.direction).to_ascii_lowercase();
        format!("{name}#{id:05x}(direction: {direction})")
    } else if let Some(command) = binding
        .intent
        .downcast_command::<incular_gestures::Command>()
    {
        command.name().to_owned()
    } else {
        format!("{name}#{id:05x}")
    }
}

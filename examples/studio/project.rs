//! The project the studio opens: its own source code, embedded at build time.

use super::state::TreeNode;

/// Every file as its path and contents, folders first as in the explorer.
const FILES: &[(&str, &str)] = &[
    (
        "tests/example_tests.rs",
        include_str!("tests/example_tests.rs"),
    ),
    ("tests/simulations.rs", include_str!("tests/simulations.rs")),
    (
        "views/activity_bar.rs",
        include_str!("views/activity_bar.rs"),
    ),
    (
        "views/bottom_panel.rs",
        include_str!("views/bottom_panel.rs"),
    ),
    (
        "views/command_palette.rs",
        include_str!("views/command_palette.rs"),
    ),
    ("views/components.rs", include_str!("views/components.rs")),
    ("views/editor.rs", include_str!("views/editor.rs")),
    ("views/inspector.rs", include_str!("views/inspector.rs")),
    (
        "views/interactive_canvas.rs",
        include_str!("views/interactive_canvas.rs"),
    ),
    ("views/mod.rs", include_str!("views/mod.rs")),
    (
        "views/project_tree.rs",
        include_str!("views/project_tree.rs"),
    ),
    ("views/settings.rs", include_str!("views/settings.rs")),
    ("views/status_bar.rs", include_str!("views/status_bar.rs")),
    ("views/title_bar.rs", include_str!("views/title_bar.rs")),
    ("Cargo.toml", include_str!("Cargo.toml")),
    ("Incular.toml", include_str!("Incular.toml")),
    ("commands.rs", include_str!("commands.rs")),
    ("highlight.rs", include_str!("highlight.rs")),
    ("localization.rs", include_str!("localization.rs")),
    ("main.rs", include_str!("main.rs")),
    ("project.rs", include_str!("project.rs")),
    ("restoration.rs", include_str!("restoration.rs")),
    ("state.rs", include_str!("state.rs")),
    ("theme.rs", include_str!("theme.rs")),
];

/// The files of the project, as their paths and contents.
pub fn files() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES.iter().copied()
}

/// The text of a project file, or a stub for a generated stress node.
#[must_use]
pub fn contents(path: &str) -> String {
    FILES.iter().find(|(name, _)| *name == path).map_or_else(
        || format!("//! {path}\n"),
        |(_, text)| text.replace("\r\n", "\n"),
    )
}

/// The rows of the explorer in display order. `count` pads the project with
/// generated modules, to see the tree stay fast with 100,000 rows.
#[must_use]
pub fn nodes(count: usize) -> Vec<TreeNode> {
    let mut nodes = vec![TreeNode::folder("incular-studio", ".", 0)];
    let mut folder = "";
    for (path, _) in FILES {
        let depth = match path.split_once('/') {
            Some((parent, _)) => {
                if parent != folder {
                    folder = parent;
                    nodes.push(TreeNode::folder(parent, parent, 1));
                }
                2
            }
            None => 1,
        };
        nodes.push(TreeNode::file(path, depth));
    }
    for index in nodes.len()..count {
        let module = index / 10;
        if index % 10 == 0 {
            let name = format!("module_{module}");
            nodes.push(TreeNode::folder(&name, &format!("generated/{name}"), 1));
        } else {
            nodes.push(TreeNode::file(
                &format!("generated/module_{module}/item_{index}.rs"),
                2,
            ));
        }
    }
    nodes
}

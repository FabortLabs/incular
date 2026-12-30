//! Two trees that exchange files. The left one loads a folder when it opens
//! and moves files by dragging or with Alt and the arrow keys. The right one
//! starts empty; a button fills it with 100,000 rows, of which only those on
//! screen exist as widgets.

use incular::controls::{
    TreeController, TreeDragGroup, TreeNode, TreePlace, TreeRow, TreeSelection, TreeView,
};
use incular::material::OutlinedButton;
use incular::prelude::*;
use incular::runtime::sleep;
use std::{cell::OnceCell, time::Duration};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// What a node stands for. Its key is a number of its own.
#[derive(Clone)]
struct Entry {
    name: String,
    folder: bool,
}

type Files = TreeController<u32, Entry>;

fn file(key: u32, name: impl Into<String>) -> TreeNode<u32, Entry> {
    let name = name.into();
    TreeNode::new(
        key,
        Entry {
            name,
            folder: false,
        },
    )
}

fn folder(
    key: u32,
    name: impl Into<String>,
    children: impl IntoIterator<Item = TreeNode<u32, Entry>>,
) -> TreeNode<u32, Entry> {
    let name = name.into();
    TreeNode::new(key, Entry { name, folder: true }).children(children)
}

fn project() -> [TreeNode<u32, Entry>; 5] {
    [
        folder(
            1,
            "src",
            [
                folder(
                    2,
                    "views",
                    [
                        file(3, "editor.rs"),
                        file(4, "sidebar.rs"),
                        file(5, "status_bar.rs"),
                    ],
                )
                .expanded(true),
                folder(6, "model", [file(7, "document.rs"), file(8, "history.rs")]),
                file(9, "main.rs"),
                file(10, "theme.rs"),
            ],
        )
        .expanded(true),
        folder(11, "assets", [file(12, "icon.svg"), file(13, "logo.png")]),
        TreeNode::lazy(
            14,
            Entry {
                name: "target (loads when opened)".into(),
                folder: true,
            },
        ),
        file(15, "Cargo.toml"),
        file(16, "README.md"),
    ]
}

fn main() {
    // Opening the lazy folder asks for its files, which a task then "reads".
    let wanted = Signal::new(None);
    let asked = wanted.clone();
    let files = TreeController::new(project())
        .selection_mode(TreeSelection::Multiple)
        .on_load(move |_, key| {
            asked.set(Some(*key));
        });
    let listing = OnceCell::new();
    let shelf =
        TreeController::new([folder(100, "Shelf", [])]).selection_mode(TreeSelection::Multiple);
    let group = TreeDragGroup::new();
    let last = Signal::new(String::from("Nothing yet"));

    let mut options = WindowOptions::new("Tree view");
    options.initial_logical_size = Size::new(900.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        if let Some(key) = wanted.get() {
            listing.get_or_init(|| {
                let tree = files.clone();
                cx.spawn_into(sleep(Duration::from_millis(700)), move |_, _| {
                    let _ = tree.set_children(&key, [file(20, "debug"), file(21, "release")]);
                })
            });
        }
        ui.page(
            "Tree view",
            "Drag files between the trees, or move them with Alt and the arrow keys.",
            [ui.pair(
                files_card(&ui, &files, &group, &last),
                shelf_card(&ui, &shelf, &group, &last),
            )],
        )
    })
    .expect("valid tree view application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native tree view application");
}

fn files_card(
    ui: &Ui,
    files: &Files,
    group: &TreeDragGroup<u32, Entry>,
    last: &Signal<String>,
) -> Widget {
    let (opened, closed) = (files.clone(), files.clone());
    ui.section(
        "Files",
        last.get(),
        ui.stack([
            tree(ui, "Files", files, group, last),
            ui.flow([
                OutlinedButton::new("Expand all")
                    .on_click(move || opened.expand_all())
                    .into(),
                OutlinedButton::new("Collapse all")
                    .on_click(move || closed.collapse_all())
                    .into(),
            ]),
        ]),
    )
}

fn shelf_card(
    ui: &Ui,
    shelf: &Files,
    group: &TreeDragGroup<u32, Entry>,
    last: &Signal<String>,
) -> Widget {
    let filled = shelf.clone();
    ui.section(
        "Shelf",
        format!(
            "Rows: {}, selected: {}",
            shelf.row_count(),
            shelf.selected().len()
        ),
        ui.stack([
            tree(ui, "Shelf", shelf, group, last),
            ui.flow([OutlinedButton::new("Add 100,000 files")
                .on_click(move || {
                    let folders = (0..1_000).map(|index| {
                        let first = 1_000 + index * 101;
                        let files =
                            (1..=100).map(move |n| file(first + n, format!("file_{n:03}.txt")));
                        folder(first, format!("folder_{index:03}"), files).expanded(true)
                    });
                    // A second click finds the keys taken and changes nothing.
                    let _ = filled.insert_all(folders, &TreePlace::End);
                })
                .into()]),
        ]),
    )
}

fn tree(
    ui: &Ui,
    name: &str,
    files: &Files,
    group: &TreeDragGroup<u32, Entry>,
    last: &Signal<String>,
) -> Widget {
    let (row_ui, opened, moved) = (ui.clone(), last.clone(), last.clone());
    let (names, kinds) = (files.clone(), files.clone());
    let view = TreeView::labeled(files, |entry: &Entry| entry.name.clone())
        .semantic_label(name)
        .row(move |row| entry_row(&row_ui, row))
        .drag_group(group)
        // A file has no inside.
        .can_drop(move |change| match &change.place {
            TreePlace::Inside(key) => kinds.value(key).is_some_and(|entry| entry.folder),
            _ => true,
        })
        .on_move(move |change| {
            moved.set(format!("Moved {}", change.keys.len()));
        })
        .on_activate(move |key| {
            if let Some(entry) = names.value(key) {
                opened.set(format!("Opened {}", entry.name));
            }
        });
    let frame = Container::new()
        .padding(EdgeInsets::symmetric(0.0, 4.0))
        .decoration(
            BoxDecoration::new()
                .color(ui.canvas)
                .border(ui.hairline())
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(view);
    SizedBox::new().height(400.0).child(frame).into()
}

/// An icon in front of the name. The tree adds the indentation, the arrow and
/// the background.
fn entry_row(ui: &Ui, row: &TreeRow<u32, Entry>) -> Widget {
    let icon = match (row.value.folder, row.expanded) {
        (false, _) => icons::FILE,
        (true, false) => icons::FOLDER,
        (true, true) => icons::FOLDER_OPEN,
    };
    let color = if row.value.folder {
        ui.colors.primary
    } else {
        ui.colors.on_surface_variant
    };
    let name = Text::new(row.value.name.clone())
        .max_lines(Some(1))
        .overflow(TextOverflow::Ellipsis);
    Row::new([icons::icon(icon, 16.0, color), Expanded::new(name).into()])
        .spacing(8.0)
        .into()
}

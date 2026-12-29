//! The explorer: a lazy list over the project's folders and files.
//!
//! Only the visible rows are built, so it stays fast with 100,000 nodes
//! (`INCULAR_STUDIO_STRESS_TREE=100000`).

use super::super::{icons, state::StudioState};
use super::components::View;
use incular::prelude::*;

const ROW_HEIGHT: f32 = 26.0;

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let rows = visible_rows(state);
    let count = rows.len();
    let active = state.active_document().map(|document| document.path);
    let row_view = view.clone();
    let list = ListView::builder(count, move |index| {
        build_row(&row_view, rows[index], active.as_deref())
    })
    .controller(state.tree_scroll.clone())
    .padding(EdgeInsets::only(6.0, 0.0, 6.0, 8.0));
    let header = Container::new()
        .height(36.0)
        .padding(EdgeInsets::symmetric(14.0, 0.0))
        .child(Row::new([view.section_title(view.strings.project_tree)]));
    Container::new()
        .color(view.theme.surface)
        .child(Column::new([
            Widget::from(header),
            Expanded::new(list).into(),
        ]))
        .into()
}

/// The indices of the nodes outside collapsed folders.
fn visible_rows(state: &StudioState) -> Vec<usize> {
    let collapsed = state.collapsed.get();
    let mut rows = Vec::new();
    let mut hidden_below = usize::MAX;
    for (index, node) in state.nodes.iter().enumerate() {
        if node.depth > hidden_below {
            continue;
        }
        rows.push(index);
        hidden_below = if node.is_dir && collapsed.contains(&node.path) {
            node.depth
        } else {
            usize::MAX
        };
    }
    rows
}

fn build_row(view: &View, index: usize, active: Option<&str>) -> Widget {
    let theme = &view.theme;
    let node = &view.state.nodes[index];
    let selected = active == Some(&node.path);
    let open = !view.state.collapsed.get().contains(&node.path);
    let marker = |icon| icons::icon(icon, 14.0, theme.text_muted);
    let (chevron, icon) = if node.is_dir {
        let (chevron, folder) = if open {
            (icons::CHEVRON_DOWN, icons::FOLDER_OPEN)
        } else {
            (icons::CHEVRON_RIGHT, icons::FOLDER)
        };
        (marker(chevron), icons::icon(folder, 16.0, theme.info))
    } else {
        (
            SizedBox::new().width(14.0).into(),
            view.file_icon(&node.path, 16.0),
        )
    };
    let ink = if selected || node.is_dir {
        theme.text_primary
    } else {
        theme.text_secondary
    };
    let content = Row::new([
        SizedBox::new().width(node.depth as f32 * 12.0).into(),
        chevron,
        SizedBox::new().width(4.0).into(),
        icon,
        SizedBox::new().width(8.0).into(),
        Expanded::new(view.text(&node.name, ink)).into(),
    ]);

    let state = view.state.clone();
    let compact = view.compact;
    view.row(content, selected, ROW_HEIGHT, move || {
        let node = &state.nodes[index];
        if node.is_dir {
            state.collapsed.update(|collapsed| {
                if !collapsed.remove(&node.path) {
                    collapsed.insert(node.path.clone());
                }
            });
        } else {
            state.open(&node.path);
            if compact {
                state.sidebar_visible.set(false);
            }
        }
    })
}

//! The editor of a cell.
//!
//! It lies in a layer over the cells and not in its cell, so that it stays the
//! same editor, with its focus, wherever its row goes. When it loses the focus,
//! the user has left it.

use super::{
    cells::frame,
    controller::{DataGridController, Edit},
    geometry::Geometry,
    style::DataGridStyle,
};
use crate::EDITOR_SELECTION_COLOR;
use incular_widgets::{
    Builder, ClipRect, EditableText, Focus, Listener, Padding, PointerSignalResolver, Positioned,
    Semantics, SizedBox, Stack, Widget,
};
use std::rc::Rc;

/// The layer with the open editor, if there is one.
pub(super) fn layer(
    controller: &DataGridController,
    geometry: &Geometry,
    titles: Rc<[Rc<str>]>,
    style: &Rc<DataGridStyle>,
) -> Widget {
    let (controller, geometry, style) = (controller.clone(), geometry.clone(), style.clone());
    // Builds again when the grid scrolls, so that the editor goes along.
    let layer = Builder::new(move |_| {
        let Some(edit) = controller.edit() else {
            return SizedBox::shrink().into();
        };
        let cell = geometry.cell(edit.cell, controller.scroll());
        let room = geometry.room(edit.cell.column);
        let ring = if edit.error.is_some() {
            style.error
        } else {
            style.focus
        };
        let label = titles.get(edit.cell.column).cloned().unwrap_or_default();
        let key = edit.number;
        let editor = frame(
            Padding::new(
                style.cell_padding,
                editor(&controller, edit, &label, &style),
            ),
            style.background,
            Some(ring),
            &style,
            geometry.rtl,
        );
        let scrolled = controller.clone();
        let editor = Listener::new(editor).on_pointer_signal(move |event| {
            // The cells below would have scrolled.
            let controller = scrolled.clone();
            PointerSignalResolver::register(&event, move |event| {
                let (horizontal, vertical) = controller.scroll_controllers();
                horizontal.scroll_by(event.scroll_delta.x);
                vertical.scroll_by(event.scroll_delta.y);
            });
        });
        let placed = Positioned::new(editor)
            .left(cell.origin.x - room.origin.x)
            .top(cell.origin.y - room.origin.y)
            .width(cell.size.width)
            .height(cell.size.height);
        let clipped = ClipRect::new(Stack::new([Widget::from(placed)]));
        let clipped = Positioned::new(clipped)
            .left(room.origin.x)
            .top(room.origin.y)
            .width(room.size.width)
            .height(room.size.height);
        // Another cell gets another editor.
        Widget::from(Stack::new([Widget::from(clipped)])).with_key(key)
    });
    Positioned::fill(layer).into()
}

fn editor(
    controller: &DataGridController,
    edit: Edit,
    label: &str,
    style: &DataGridStyle,
) -> Widget {
    let focus = edit.focus.clone();
    let number = edit.number;
    let (submitted, editing) = (controller.clone(), focus.clone());
    let editor = EditableText::new(edit.editor)
        .focus_node(focus)
        // The first typed letter is already in the editor.
        .select_all_on_focus(false)
        .center_single_line_vertically(true)
        .platform_tap_selection(true)
        .selection_color(EDITOR_SELECTION_COLOR)
        .cursor_color(style.focus)
        .style(style.text.clone())
        .context_menu_builder_rc(Some(
            crate::text_context_menu::default_text_context_menu_builder(),
        ))
        // Phones have no Enter key event, only the action of their keyboard.
        .on_submit(move |_| {
            // That action also takes focus away. Refused text needs it back.
            if submitted.is_editing(number) && !submitted.commit_edit() {
                editing.request_focus();
            }
        });
    let left = controller.clone();
    let field = Focus::new(editor)
        .can_request_focus(false)
        .skip_traversal(true)
        .include_semantics(false)
        .on_focus_change(move |has_focus| {
            if !has_focus && left.is_editing(number) {
                left.finish_edit();
            }
        });
    let mut semantics = Semantics::new(field)
        .label(label)
        .invalid(edit.error.is_some());
    if let Some(error) = &edit.error {
        semantics = semantics.hint(&**error);
    }
    semantics.into()
}

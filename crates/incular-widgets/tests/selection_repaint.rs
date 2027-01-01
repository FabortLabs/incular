//! A layout repaints the texts of a selection area only for a selection.

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::*;
use incular_widgets::{
    Column, ScrollController, SelectionAreaController, SingleChildScrollView, Text, TextDirection,
};

const TEXTS: u64 = 40;

#[test]
fn a_layout_without_a_selection_leaves_the_texts_painted() {
    let (area, scroll) = (SelectionAreaController::new(), ScrollController::new());
    let texts = (0..TEXTS)
        .map(|index| {
            Text::new(format!("Paragraph {index}"))
                .text_direction(TextDirection::Ltr)
                .into()
        })
        .collect::<Vec<Widget>>();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::selection_area(
            area.clone(),
            SingleChildScrollView::new(Column::new(texts))
                .controller(scroll.clone())
                .into(),
        ))
        .unwrap();
    let mut first = root;
    while !tree.children(first).unwrap().is_empty() {
        first = tree.children(first).unwrap()[0];
    }
    let painted = |tree: &mut WidgetTree, offset| {
        scroll.jump_to(offset);
        tree.layout(Constraints::tight(Size::new(200., 2_000.)))
            .unwrap();
        let before = tree.diagnostics().paints;
        let _ = tree.paint();
        tree.diagnostics().paints - before
    };
    assert!(painted(&mut tree, 0.) >= TEXTS);
    assert!(area.selection_geometry().has_content);
    assert!(painted(&mut tree, 1.) < TEXTS);

    assert!(tree.selectable_text_select_all(first));
    assert!(area.selected_text().starts_with("Paragraph 0"));
    assert!(painted(&mut tree, 2.) >= TEXTS);
    assert!(painted(&mut tree, 3.) >= TEXTS);

    assert!(tree.selectable_text_clear_selection(first));
    assert_eq!(area.selected_text(), "");
    assert!(painted(&mut tree, 4.) >= TEXTS);
    assert!(painted(&mut tree, 5.) < TEXTS);
}

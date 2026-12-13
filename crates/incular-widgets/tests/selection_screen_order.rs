//! A selection area orders its selectables by screen position, as
//! Flutter's `SelectableRegion` does: boxes within three pixels vertically
//! share a row, a box that horizontally encloses another comes first, and
//! equal boxes keep their child order.

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_widgets::internal::*;
use incular_widgets::{Positioned, SelectionAreaController, Stack, Text, TextDirection};

fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(left, top), Size::new(width, height))
}

/// Selects everything in an area whose texts sit at `boxes`, in child
/// order, and returns the copied text.
fn copied_in_screen_order(boxes: &[(&str, Rect)]) -> String {
    let controller = SelectionAreaController::new();
    let children: Vec<Widget> = boxes
        .iter()
        .map(|&(text, at)| {
            Positioned::from_rect(at, Text::new(text).text_direction(TextDirection::Ltr)).into()
        })
        .collect();
    let mut tree = WidgetTree::new();
    let area = tree
        .mount(Widget::selection_area(
            controller.clone(),
            Stack::new(children).into(),
        ))
        .expect("mount selection area");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    let stack = tree.children(area).expect("area child")[0];
    let first = tree.children(stack).expect("positioned")[0];
    let label = tree.children(first).expect("text")[0];
    assert!(tree.selectable_text_select_all(label));
    controller.selected_text()
}

#[test]
fn screen_order_uses_a_strict_three_pixel_vertical_threshold() {
    let right_high = rect(35., 0., 20., 10.);
    for (top, expected) in [(2.99, "LR"), (3., "RL"), (3.01, "RL")] {
        assert_eq!(
            copied_in_screen_order(&[("R", right_high), ("L", rect(0., top, 20., 10.))]),
            expected,
            "left box at {top}"
        );
    }
}

#[test]
fn screen_order_prefers_horizontal_enclosure_and_keeps_equal_boxes_stable() {
    let outer = rect(10., 15., 60., 12.);
    let inner = rect(25., 15., 20., 12.);
    assert_eq!(copied_in_screen_order(&[("I", inner), ("O", outer)]), "OI");
    assert_eq!(copied_in_screen_order(&[("O", outer), ("I", inner)]), "OI");
    assert_eq!(copied_in_screen_order(&[("A", outer), ("B", outer)]), "AB");
    assert_eq!(copied_in_screen_order(&[("B", outer), ("A", outer)]), "BA");
}

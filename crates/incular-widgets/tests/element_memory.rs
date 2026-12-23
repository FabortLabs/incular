use std::mem::size_of;

use incular_widgets::internal::{Element, WidgetTree};
use incular_widgets::{Column, Text, Widget};

/// The size of the element field that `_field` reads.
#[cfg(feature = "devtools")]
fn size_of_field<T>(_field: fn(&Element) -> &T) -> usize {
    size_of::<T>()
}

#[test]
fn ordinary_elements_keep_cold_state_out_of_common_record() {
    let children = (0..1_000)
        .map(|index| {
            Widget::from(
                Text::new(format!("item {index}"))
                    .text_direction(incular_widgets::TextDirection::Ltr),
            )
        })
        .collect::<Vec<_>>();
    let mut tree = WidgetTree::new();
    tree.mount(Column::new(children).into())
        .expect("mount ordinary elements");

    assert_eq!(tree.element_count(), 1_001);
    let size = size_of::<Element>();
    // The workspace suite builds with DevTools, whose counters add to the
    // record; the limit is for what every application pays.
    #[cfg(feature = "devtools")]
    let size = size - size_of_field(|element| &element.dev);
    #[cfg(target_pointer_width = "64")]
    assert!(size <= 120, "common Element record is {size} bytes");
    eprintln!(
        "element_size={size} common_element_bytes={}",
        tree.element_count() * size
    );
}

#[test]
fn render_descriptors_keep_the_general_backdrop_filter_out_of_line() {
    let size = size_of::<incular_widgets::internal::RenderKind>();
    assert!(size <= 128, "retained RenderKind is {size} bytes");
    eprintln!("render_kind_size={size}");
}

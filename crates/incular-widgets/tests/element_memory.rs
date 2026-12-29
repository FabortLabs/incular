use std::collections::HashSet;
use std::mem::size_of;

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::internal::{Element, RenderKind, WidgetTree};
use incular_widgets::{Column, Container, Padding, Text, TextDirection, Widget};

/// The size of the element field that `_field` reads.
#[cfg(feature = "devtools")]
fn size_of_field<T>(_field: fn(&Element) -> &T) -> usize {
    size_of::<T>()
}

#[test]
fn ordinary_elements_keep_cold_state_out_of_common_record() {
    let children = (0..1_000)
        .map(|index| {
            Widget::from(Text::new(format!("item {index}")).text_direction(TextDirection::Ltr))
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
    let size = size_of::<RenderKind>();
    assert!(size <= 128, "retained RenderKind is {size} bytes");
    eprintln!("render_kind_size={size}");
}

/// The cards of a list repeat a padding and a background in turn. Which of
/// them share a slot of the cache is up to the hash, so this goes through
/// twice as many paddings as it has slots.
#[test]
fn repeated_cards_share_one_padding_and_one_background() {
    const CARDS: usize = 10;
    for padding in 1..=128_u8 {
        let cards = (0..CARDS).map(|_| {
            Widget::from(Padding::all(
                f32::from(padding),
                Container::new()
                    .background(Color::rgba(240, 240, 240, 255))
                    .radius(8.)
                    .child(Text::new("card").text_direction(TextDirection::Ltr)),
            ))
        });
        let mut tree = WidgetTree::new();
        let root = tree.mount(Column::new(cards).into()).expect("mount cards");
        tree.layout(Constraints::tight(Size::new(600., 6000.)))
            .expect("layout cards");

        let (mut paddings, mut backgrounds) = (Vec::new(), Vec::new());
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            let render = tree.render_id(id).expect("mounted element");
            let kind = tree.render_object_kind(render).expect("render object");
            match kind {
                RenderKind::Padding { .. } => paddings.push(std::ptr::from_ref(kind)),
                RenderKind::Decorated { .. } => backgrounds.push(std::ptr::from_ref(kind)),
                _ => {}
            }
            pending.extend(tree.children(id).expect("mounted element"));
        }
        for (name, kinds) in [("padding", paddings), ("background", backgrounds)] {
            assert_eq!(kinds.len(), CARDS, "{name} of every card");
            let allocations = kinds.into_iter().collect::<HashSet<_>>().len();
            assert_eq!(allocations, 1, "{name} of cards padded by {padding}");
        }
    }
}

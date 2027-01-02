//! Jump to a tile in a large masonry grid without building its prefix.
//! Run with `cargo run -p incular-widgets --example masonry_item_scroll`.
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_scroll::{ItemScrollController, ItemTarget};
use incular_widgets::{GridView, SizedBox, SliverGridDelegate, Widget, internal::WidgetTree};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let items = ItemScrollController::starting_at(ItemTarget::centered(500));
    let grid = GridView::builder(
        10_000,
        SliverGridDelegate::fixed_cross_axis_count(3).main_axis_spacing(8.),
        |index| {
            SizedBox::new()
                .height(48. + (index % 7) as f32 * 16.)
                .child(Widget::box_(Size::new(1., 1.), Color::WHITE))
        },
    )
    .masonry()
    .item_controller(&items);
    let mut tree = WidgetTree::new();
    tree.mount(grid.into())?;
    let viewport = Constraints::tight(Size::new(360., 400.));
    tree.layout(viewport)?;
    println!("Initially visible: {:?}", items.visible_indices());
    items.jump_to(ItemTarget::centered(900));
    tree.layout(viewport)?;
    println!("Tile 900: {:?}", items.item_position(900));
    println!("Now visible: {:?}", items.visible_indices());
    Ok(())
}

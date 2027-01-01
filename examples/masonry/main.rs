//! A board of ten thousand notes of different lengths in a masonry grid.
//! The number of columns follows the width of the window.
use incular::prelude::*;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const NOTES: usize = 10_000;
const TEXT: &str = "Each note is as tall as its words need. ";

fn note(index: usize) -> Container {
    let tint = [
        Color::rgba(255, 236, 179, 255),
        Color::rgba(200, 230, 201, 255),
        Color::rgba(187, 222, 251, 255),
        Color::rgba(248, 207, 216, 255),
    ][index * 7 % 4];
    Container::builder()
        .decoration(
            BoxDecoration::new()
                .color(tint)
                .border_radius(BorderRadius::circular(10.0)),
        )
        .padding(EdgeInsets::all(12.0))
        .child(Text::new(format!(
            "Note {index}. {}",
            TEXT.repeat(index * 5 % 7 + 1)
        )))
        .build()
}

fn main() {
    let mut options = WindowOptions::new("Masonry");
    options.initial_logical_size = Size::new(720.0, 640.0);
    let app = Application::new_with_options(options, |cx| -> Widget {
        let page = match cx.brightness() {
            Brightness::Light => Color::WHITE,
            Brightness::Dark => Color::rgba(25, 26, 30, 255),
        };
        let columns = SliverGridDelegate::max_cross_axis_extent(240.0)
            .main_axis_spacing(10.0)
            .cross_axis_spacing(10.0);
        let board = GridView::builder(NOTES, columns, note)
            .padding(EdgeInsets::all(10.0))
            .masonry();
        let window = Container::builder()
            .color(page)
            .child(DefaultTextStyle::new(
                TextStyle::new()
                    .font_size(14.0)
                    .color(Color::rgba(40, 42, 48, 255)),
                board,
            ))
            .build();
        Directionality::new(TextDirection::Ltr, window).into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native masonry application");
}

//! The sliver protocol: an app bar and a section header stay at the top while
//! a lazy grid of 80 cards moves underneath them.

use incular::prelude::*;
use incular::widgets::internal::{Sliver, SliverAppBar};
use ui::{TONES, Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const ALBUMS: [(&str, &str); 8] = [
    ("Mountains", icons::IMAGE),
    ("City walks", icons::GLOBE),
    ("Family", icons::USERS),
    ("Garden", icons::SUN),
    ("Night sky", icons::MOON),
    ("Favorites", icons::HEART),
    ("Screenshots", icons::GRID),
    ("Archive", icons::ARCHIVE),
];
const CARDS: usize = 80;

fn main() {
    let controller = ScrollController::new();
    let app = Application::new(move |cx| {
        let ui = Ui::new(cx);
        let width = cx.viewport().width;
        let margin = if ui.compact { 16.0 } else { 24.0 };
        let columns = ((width - 2.0 * margin) / 170.0).floor().max(2.0) as usize;
        let card = ui.clone();
        let slivers: Vec<Box<dyn Sliver>> = vec![
            Box::new(
                SliverAppBar::new(bar(&ui, width, margin))
                    .expanded_height(64.0)
                    .pinned(true),
            ),
            Box::new(SliverToBoxAdapter::new(Padding::symmetric(
                margin,
                16.0,
                ui.stack([ui
                    .body("Scroll: the title and the section header stay, the albums are built as they come into view.")
                    .color(ui.colors.on_surface_variant)
                    .into()]),
            ))),
            Box::new(
                SliverPersistentHeader::new(48.0, section(&ui, width, margin)).pinned(true),
            ),
            Box::new(SliverPadding::new(
                EdgeInsets::symmetric(margin, 12.0),
                SliverGrid::builder(
                    CARDS,
                    SliverGridDelegate::fixed_cross_axis_count(columns)
                        .main_axis_extent(132.0)
                        .main_axis_spacing(12.0)
                        .cross_axis_spacing(12.0),
                    move |index| album(&card, index),
                ),
            )),
        ];
        ui.app(CustomScrollView::new(slivers).controller(controller.clone()))
    })
    .expect("valid sliver application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native sliver application");
}

/// A bar that hides what scrolls under it.
fn strip(ui: &Ui, width: f32, height: f32, margin: f32, child: Widget) -> Widget {
    let line = Align::new(Alignment::BOTTOM_LEFT, ui.divider());
    Container::new()
        .width(width)
        .height(height)
        .color(ui.canvas)
        .child(Stack::new([
            Align::new(
                Alignment::CENTER_LEFT,
                Padding::symmetric(margin, 0.0, child),
            ),
            line,
        ]))
        .into()
}

fn bar(ui: &Ui, width: f32, margin: f32) -> Widget {
    strip(ui, width, 64.0, margin, ui.heading("Albums").into())
}

fn section(ui: &Ui, width: f32, margin: f32) -> Widget {
    let row = Row::new([
        Expanded::new(ui.title("All albums")).into(),
        Widget::from(ui.muted(format!("{CARDS} albums"))),
    ]);
    strip(ui, width, 48.0, margin, row.into())
}

fn album(ui: &Ui, index: usize) -> Widget {
    let (name, icon) = ALBUMS[index % ALBUMS.len()];
    let tone = TONES[index % TONES.len()];
    let cover = Container::new()
        .color(ui::fade(tone, if ui.is_dark() { 90 } else { 34 }))
        .alignment(Alignment::CENTER)
        .child(icons::icon(
            icon,
            26.0,
            if ui.is_dark() { Color::WHITE } else { tone },
        ));
    ui.surface(ClipRRect::new(
        11.0,
        Column::new([
            Expanded::new(cover).into(),
            ui.divider(),
            Padding::symmetric(
                12.0,
                9.0,
                Row::new([
                    Expanded::new(ui.strong(name)).into(),
                    Widget::from(ui.muted(format!("{}", 12 + index * 7 % 90))),
                ]),
            )
            .into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch),
    ))
}

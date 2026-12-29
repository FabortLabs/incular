//! Layout widgets for the harder cases: limits in an endless axis, children
//! larger than their parent, flex factors, overlays, and scaled or turned
//! content.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let mut options = WindowOptions::new("Layout");
    options.initial_logical_size = Size::new(880.0, 780.0);
    let app = Application::new_with_options(options, |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Layout",
            "Widgets for the cases rows and columns do not cover.",
            [
                ui.section(
                    "Expanded, Flexible and Spacer",
                    "Two parts, one part and an empty part of what the fixed 88 px leave.",
                    flex(),
                ),
                limited(&ui),
                ui.pair(overflow(&ui), measured(&ui)),
                ui.pair(overlays(&ui), indexed(&ui)),
                fitted(&ui),
            ],
        )
    })
    .expect("valid layout-complete application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native layout-complete application");
}

fn flex() -> Widget {
    Row::new([
        Expanded::new(tile("2", ui::BLUE)).flex(2).into(),
        Flexible::new(tile("1", ui::TEAL)).flex(1).into(),
        Widget::from(Spacer::new().flex(1)),
        SizedBox::new()
            .width(88.0)
            .child(tile("88 px", ui::SLATE))
            .into(),
    ])
    .spacing(8.0)
    .into()
}

fn limited(ui: &Ui) -> Widget {
    ui.section(
        "LimitedBox",
        "The page scrolls, so its height has no end. The limit of 72 px holds there.",
        LimitedBox::new(
            Container::new()
                .height(400.0)
                .child(tile("72 px", ui::BLUE)),
        )
        .max_height(72.0),
    )
}

fn overflow(ui: &Ui) -> Widget {
    let wide = tile("460 px wide", ui::fade(ui::TEAL, 235));
    ui.section(
        "OverflowBox",
        "The child is wider than its box; the clip cuts off the rest.",
        frame(
            ui,
            72.0,
            OverflowBox::new(wide)
                .min_width(460.0)
                .max_width(460.0)
                .min_height(40.0)
                .max_height(40.0),
        ),
    )
}

fn overlays(ui: &Ui) -> Widget {
    let label = |text: &str| ui.tag(text, ui.colors.primary);
    ui.section(
        "Positioned",
        "Children of a Stack, held at its corners.",
        frame(
            ui,
            120.0,
            Stack::new([
                Positioned::new(label("Top left")).left(12.0).top(12.0),
                Positioned::new(label("Top right")).right(12.0).top(12.0),
                Positioned::new(label("Bottom left"))
                    .left(12.0)
                    .bottom(12.0),
                Positioned::new(label("Bottom right"))
                    .right(12.0)
                    .bottom(12.0),
            ]),
        ),
    )
}

fn indexed(ui: &Ui) -> Widget {
    let page = |text: &str| Widget::from(Center::new(ui.title(text)));
    ui.section(
        "IndexedStack",
        "Keeps all of its children and shows one of them.",
        frame(
            ui,
            120.0,
            IndexedStack::new(vec![page("First child"), page("Second child")]).index(1),
        ),
    )
}

fn fitted(ui: &Ui) -> Widget {
    // `Transform` only paints: layout still sees the card upright.
    let card = SizedBox::from_size(Size::new(320.0, 96.0)).child(tile("320 × 96", ui::BLUE));
    ui.section(
        "FittedBox and Transform",
        "A turned card with room for its corners, scaled down until it fits.",
        frame(
            ui,
            120.0,
            FittedBox::new(Padding::all(32.0, Transform::rotation(-0.12, card)))
                .fit(BoxFit::Contain),
        ),
    )
}

fn measured(ui: &Ui) -> Widget {
    let (title, note) = (ui.clone(), ui.clone());
    ui.section(
        "LayoutBuilder",
        "Builds its child from the space there is.",
        frame(
            ui,
            72.0,
            LayoutBuilder::new(move |_, space| {
                let width = space.max_width();
                Center::new(
                    Column::new([
                        title.heading(format!("{width:.0} px")),
                        note.muted("available width"),
                    ])
                    .main_axis_size(MainAxisSize::Min),
                )
                .into()
            }),
        ),
    )
}

/// A box of fixed height that clips what sticks out.
fn frame(ui: &Ui, height: f32, child: impl Into<Widget>) -> Widget {
    Container::new()
        .height(height)
        .decoration(
            BoxDecoration::new()
                .color(ui.canvas)
                .border(ui.hairline())
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(ClipRRect::new(8.0, child))
        .into()
}

fn tile(label: &str, color: Color) -> Widget {
    Container::new()
        .height(40.0)
        .alignment(Alignment::CENTER)
        .decoration(
            BoxDecoration::new()
                .color(color)
                .border_radius(BorderRadius::circular(6.0)),
        )
        .child(Text::new(label).style(ui::style(13.0, FontWeight::W600, Color::WHITE)))
        .into()
}

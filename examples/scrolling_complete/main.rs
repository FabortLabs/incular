//! A long list inside a page that scrolls too. The wheel moves the list
//! first; what is left over at its top or bottom moves the page, once. The
//! rows have two heights, and only the ones in view are built.

use incular::prelude::*;
use incular::widgets::internal::ScrollView;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const MESSAGES: [(&str, &str); 6] = [
    ("Release 2.4 is out", "All checks passed after 14 minutes."),
    ("Mira opened a pull request", ""),
    ("Deploy to staging finished", ""),
    ("Certificate renewed", "It is valid until March 2027."),
    ("Backup completed", ""),
    ("Tom left a review", ""),
];

fn main() {
    let page = ScrollController::new();
    let list = ScrollController::new();

    let mut options = WindowOptions::new("Nested scrolling");
    options.initial_logical_size = Size::new(720.0, 640.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let content = ui.column(
            "Nested scrolling",
            "Scroll the list to its end and keep going: the page takes over.",
            [
                activity(&ui, &list),
                ui.section(
                    "How the wheel is shared",
                    "The innermost viewport under the pointer goes first.",
                    ui.stack([
                        step(&ui, "1", "The list takes what it can still scroll."),
                        step(
                            &ui,
                            "2",
                            "At its end, the rest of the movement goes on to the page.",
                        ),
                        step(&ui, "3", "No movement counts twice, so nothing jumps."),
                    ]),
                ),
                ui.section(
                    "Rows of different heights",
                    "The list knows the height of every row without building it.",
                    ui.stack([
                        ui.fact("Rows", "2,000"),
                        ui.fact("With a second line", "Every third, 64 px"),
                        ui.fact("The others", "44 px"),
                    ]),
                ),
            ],
        );
        ui.app(ScrollView::vertical(page.clone(), content))
    })
    .expect("valid scrolling application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native scrolling application");
}

fn activity(ui: &Ui, controller: &ScrollController) -> Widget {
    let row_ui = ui.clone();
    let rows = SliverVariedExtentList::new(
        2_000,
        |index| if index % 3 == 0 { 64.0 } else { 44.0 },
        move |index| row(&row_ui, index),
    );
    let list = CustomScrollView::new([Box::new(rows) as Box<dyn Sliver>])
        .controller(controller.clone())
        .physics(ScrollPhysics::clamping());
    let header = Padding::new(
        EdgeInsets::only(16.0, 14.0, 16.0, 14.0),
        Row::new([
            icons::icon(icons::BELL, 18.0, ui.colors.on_surface),
            Expanded::new(ui.title("Activity")).into(),
            Widget::from(ui.muted("2,000 entries")),
        ])
        .spacing(10.0),
    );
    let card = Column::new([
        header.into(),
        ui.divider(),
        SizedBox::new().height(320.0).child(list).into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Stretch);
    ui.surface(card)
}

fn row(ui: &Ui, index: usize) -> Widget {
    let (title, note) = MESSAGES[index % MESSAGES.len()];
    let mut text = vec![ui.body(title)];
    if !note.is_empty() {
        text.push(ui.muted(note));
    }
    let text = Column::new(text)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start);
    let line = Row::new([
        SizedBox::new()
            .width(40.0)
            .child(ui.muted((index + 1).to_string()))
            .into(),
        Widget::from(Expanded::new(text)),
    ])
    .spacing(8.0);
    let line = Container::new()
        .padding(EdgeInsets::symmetric(16.0, 0.0))
        .alignment(Alignment::CENTER_LEFT)
        .child(line);
    Column::new([Expanded::new(line).into(), ui.divider()]).into()
}

fn step(ui: &Ui, number: &str, text: &str) -> Widget {
    Row::new([
        ui.tag(number, ui.colors.primary),
        Expanded::new(ui.body(text)).into(),
    ])
    .spacing(12.0)
    .into()
}

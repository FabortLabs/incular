//! Retained vertical scrolling: the wheel changes only the viewport transform,
//! the hundred rows are laid out and painted once.

use incular::prelude::*;
use incular::widgets::{HitTestBehavior, internal::ScrollView};
use ui::{TONES, Ui};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const TASKS: [(&str, &str); 6] = [
    ("Review the release notes", "Today"),
    ("Answer the support mail", "Today"),
    ("Plan the next sprint", "Tomorrow"),
    ("Update the price list", "Friday"),
    ("Order new keyboards", "Next week"),
    ("Book the team dinner", "Next week"),
];

fn main() {
    let controller = ScrollController::new();
    let mut options = WindowOptions::new("Scroll");
    options.initial_logical_size = Size::new(640.0, 680.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let rows = (0..100).map(|index| row(&ui, index)).collect::<Vec<_>>();
        let list = Column::new(rows).cross_axis_alignment(CrossAxisAlignment::Stretch);
        let header = Padding::new(
            EdgeInsets::only(20.0, 24.0, 20.0, 16.0),
            Column::new([ui.heading("Tasks"), ui.muted("100 rows, painted once")])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start),
        );
        ui.app(
            Column::new([
                header.into(),
                ui.divider(),
                Expanded::new(ScrollView::vertical(controller.clone(), list)).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
    })
    .expect("valid scrolling application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native scroll application");
}

fn row(ui: &Ui, index: usize) -> Widget {
    let (title, due) = TASKS[index % TASKS.len()];
    let dot = Container::new().width(8.0).height(8.0).decoration(
        BoxDecoration::new()
            .color(TONES[index % TONES.len()])
            .border_radius(BorderRadius::circular(4.0)),
    );
    let content = Row::new([
        dot.into(),
        SizedBox::new()
            .width(28.0)
            .child(ui.muted((index + 1).to_string()))
            .into(),
        Expanded::new(ui.body(title)).into(),
        Widget::from(ui.muted(due)),
    ])
    .spacing(14.0);
    let row = Column::new([Padding::symmetric(20.0, 12.0, content).into(), ui.divider()])
        .main_axis_size(MainAxisSize::Min);
    Semantics::new(
        GestureDetector::new(row)
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || eprintln!("clicked Item {index}")),
    )
    .label(format!("Item {index}"))
    .into()
}

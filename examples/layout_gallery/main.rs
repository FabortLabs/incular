//! The layout widgets, each in a card with a real use for it.

use incular::prelude::*;
use ui::{BLUE, ROSE, SLATE, TEAL, TONES, Ui};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let mut options = WindowOptions::new("Layout gallery");
    options.initial_logical_size = Size::new(960.0, 760.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Layout",
            "Rows that wrap, tables, layers, proportions and constraints.",
            [
                ui.pair(wrap(&ui), table(&ui)),
                ui.pair(stack(&ui), proportions(&ui)),
                ui.pair(baseline(&ui), visibility(&ui)),
            ],
        )
    })
    .expect("valid layout gallery application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native layout gallery application");
}

/// A filled box with a label, to show where a widget ends up.
fn tile(ui: &Ui, label: &str, color: Color) -> Widget {
    Container::new()
        .decoration(
            BoxDecoration::new()
                .color(color)
                .border_radius(BorderRadius::circular(8.0)),
        )
        .alignment(Alignment::CENTER)
        .child(ui.strong(label).color(Color::WHITE))
        .into()
}

fn wrap(ui: &Ui) -> Widget {
    let labels = [
        "layout",
        "painting",
        "accessibility",
        "animation",
        "text",
        "input",
        "desktop",
        "mobile",
        "web",
        "performance",
    ];
    let tags = labels
        .into_iter()
        .zip(TONES.into_iter().cycle())
        .map(|(label, tone)| ui.tag(label, tone));
    ui.section(
        "Wrap",
        "Starts a new line when the tags no longer fit.",
        Wrap::new(tags).spacing(8.0).run_spacing(8.0),
    )
}

fn table(ui: &Ui) -> Widget {
    let mut cells: Vec<Widget> = vec![
        ui.label("Widget").into(),
        ui.label("Purpose").into(),
        ui.label("Children").into(),
    ];
    for (name, purpose, children) in [
        ("Stack", "Layers", "Many"),
        ("AspectRatio", "Proportions", "One"),
        ("Wrap", "Flowing lines", "Many"),
    ] {
        cells.push(ui.strong(name).into());
        cells.push(ui.body(purpose).into());
        cells.push(ui.muted(children).into());
    }
    ui.section(
        "Table",
        "Keeps the cells of every column in line.",
        Table::new(3, cells).column_spacing(24.0).row_spacing(10.0),
    )
}

fn stack(ui: &Ui) -> Widget {
    let place = |alignment, child: Widget| -> Widget {
        Align::new(alignment, Padding::all(12.0, child)).into()
    };
    let front = SizedBox::from_size(Size::new(140.0, 64.0)).child(tile(ui, "In front", TEAL));
    // Later children are painted over earlier ones.
    let layers = Stack::new([
        tile(ui, "", BLUE),
        place(Alignment::TOP_LEFT, ui.tag("Top left", Color::WHITE)),
        place(Alignment::CENTER_RIGHT, front.into()),
        place(Alignment::BOTTOM_LEFT, ui.tag("Bottom left", Color::WHITE)),
    ]);
    ui.section(
        "Stack",
        "Puts its children on top of each other.",
        SizedBox::new().height(150.0).child(layers),
    )
}

fn proportions(ui: &Ui) -> Widget {
    let shape = FractionallySizedBox::new(AspectRatio::new(16.0 / 9.0, tile(ui, "16 : 9", ROSE)))
        .width_factor(0.7);
    ui.section(
        "FractionallySizedBox and AspectRatio",
        "70% of the width, and the height that gives 16 : 9.",
        shape,
    )
}

fn baseline(ui: &Ui) -> Widget {
    let baseline = |child: Text| -> Widget { Baseline::new(30.0, child).into() };
    let sizes = Row::new([
        baseline(ui.heading("Large")),
        baseline(ui.body("and small text")),
        baseline(ui.label("on one line")),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .spacing(8.0);
    let tight = ConstrainedBox::new(
        Constraints::tight(Size::new(120.0, 36.0)),
        tile(ui, "120 × 36", SLATE),
    );
    ui.section(
        "Baseline and ConstrainedBox",
        "Lines up text of different sizes, or fixes a size.",
        Column::new([sizes.into(), Widget::from(tight)])
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(12.0),
    )
}

fn visibility(ui: &Ui) -> Widget {
    let natural = UnconstrainedBox::new(ui.tag("As wide as its text", BLUE));
    let hidden = Visibility::new(ui.body("Hidden")).visible(false);
    ui.section(
        "UnconstrainedBox and Visibility",
        "Lets a child choose its own size, or leaves it out.",
        Column::new([
            Widget::from(natural),
            hidden.into(),
            ui.muted("A hidden sibling sits between these two lines.")
                .into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .spacing(12.0),
    )
}

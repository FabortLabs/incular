//! An invoice made of ordinary widgets. The print button opens the system's
//! print window, and the save button writes the same pages to a PDF file.

use incular::device::DeviceError;
use incular::material::{FilledButton, OutlinedButton};
use incular::pdf::{Document, PageFormat, Pdf};
use incular::prelude::*;
use incular::printing::PrintOutcome;
use incular::reactive::{Action, ActionError, ActionState};
use incular::text::FontWeight;
use incular::{files, printing};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const ACCENT: Color = Color::rgba(37, 99, 235, 255);
const GREY: Color = Color::rgba(100, 100, 110, 255);
const LINE: Color = Color::rgba(220, 220, 226, 255);

fn main() {
    // Both start in the click, which browsers want.
    let print = Action::new(|()| printing::print(invoice()));
    let save = Action::new(|()| files::save("invoice.pdf", invoice().bytes().to_vec()));

    let mut options = WindowOptions::new("Printing");
    options.initial_logical_size = Size::new(640.0, 420.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let printed = match print.state() {
            ActionState::Idle => "Not printed yet".to_owned(),
            ActionState::Loading => "The print window is open".to_owned(),
            ActionState::Ready(PrintOutcome::Sent) => "Sent to the printer".to_owned(),
            ActionState::Ready(PrintOutcome::Cancelled) => "Cancelled".to_owned(),
            ActionState::Ready(_) => "The system does not say whether it printed".to_owned(),
            ActionState::Error(error) => problem(&error),
        };
        let saved = match save.state() {
            ActionState::Idle => "Not saved yet".to_owned(),
            ActionState::Loading => "Choosing a place".to_owned(),
            ActionState::Ready(Some(file)) => format!("Saved as {}", file.name()),
            ActionState::Ready(None) => "Cancelled".to_owned(),
            ActionState::Error(error) => problem(&error),
        };
        let (print, save) = (print.clone(), save.clone());
        ui.page(
            "Printing",
            "The invoice is a widget tree like this window. Its text can be selected in the file.",
            [ui.section(
                "Invoice 42",
                "Two pages, with a header and page numbers.",
                ui.stack([
                    ui.flow([
                        FilledButton::new("Print")
                            .on_click(move || {
                                // Fails only when the window is closing.
                                let _ = print.dispatch(());
                            })
                            .into(),
                        OutlinedButton::new("Save PDF")
                            .on_click(move || {
                                // Fails only when the window is closing.
                                let _ = save.dispatch(());
                            })
                            .into(),
                    ]),
                    ui.fact("Printer", printed),
                    ui.fact("File", saved),
                ]),
            )],
        )
    })
    .expect("valid printing application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native printing application");
}

fn problem(error: &ActionError<DeviceError>) -> String {
    match error {
        ActionError::Operation(DeviceError::Unavailable | DeviceError::Unsupported) => {
            "Not available here".to_owned()
        }
        ActionError::Operation(error) => {
            eprintln!("{error}");
            "Did not work".to_owned()
        }
        ActionError::Runtime(_) => "The app is closing".to_owned(),
    }
}

/// The invoice as a file.
pub(crate) fn invoice() -> Pdf {
    let items = (1..=40_u32).map(|number| (format!("Hand-made shelf, size {number}"), number * 5));
    let total: u32 = items.clone().map(|(_, price)| price).sum();
    let mut blocks = vec![title(), row("Item", "Euros", true)];
    blocks.extend(items.map(|(item, price)| row(&item, &price.to_string(), false)));
    blocks.push(row("Total", &total.to_string(), true));
    Document::new("Invoice 42")
        .author("Shelves & Co")
        .language("en")
        .footer(|page| {
            text(
                &format!("Invoice 42, page {} of {}", page.number, page.total),
                11.0,
                GREY,
            )
        })
        .flow(PageFormat::A4, blocks)
        .build()
        .expect("the invoice has pages with room")
}

fn title() -> Widget {
    Padding::new(
        EdgeInsets::only(0.0, 0.0, 0.0, 24.0),
        Column::new([
            text("Shelves & Co", 28.0, ACCENT),
            text("Invoice 42, for Ada Lovelace", 14.0, GREY),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .spacing(6.0),
    )
    .into()
}

fn row(left: &str, right: &str, strong: bool) -> Widget {
    let cell = |content: &str| {
        let weight = if strong {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        Text::new(content.to_owned()).style(TextStyle::new().font_size(13.0).font_weight(weight))
    };
    let under = Border::only(
        BorderSide::NONE,
        BorderSide::NONE,
        BorderSide::new(LINE, 1.0, BorderStyle::Solid),
        BorderSide::NONE,
    );
    Container::new()
        .padding(EdgeInsets::symmetric(0.0, 7.0))
        .decoration(BoxDecoration::new().border(under))
        .child(Row::new([
            Expanded::new(cell(left)).into(),
            Widget::from(cell(right)),
        ]))
        .into()
}

fn text(content: &str, size: f32, color: Color) -> Widget {
    Text::new(content.to_owned())
        .style(TextStyle::new().font_size(size).color(color))
        .into()
}

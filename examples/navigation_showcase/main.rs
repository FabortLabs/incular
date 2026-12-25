//! Stack navigation, retained route transitions, and modal overlay state.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::{
    StackFit,
    internal::{OpacityController, TranslationController},
};
use std::time::Duration;
use ui::{BLUE, TEAL, Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const TRANSITION: Duration = Duration::from_millis(420);

/// The screen of a route. The navigator keeps it while other routes cover it.
fn screen(title: &str, description: &str, color: Color) -> Widget {
    let text =
        |text: &str, size, weight| Text::new(text).style(ui::style(size, weight, Color::WHITE));
    Container::new()
        .height(168.0)
        .padding(EdgeInsets::all(24.0))
        .decoration(
            BoxDecoration::new()
                .color(color)
                .border_radius(BorderRadius::circular(10.0)),
        )
        .child(
            Column::new([
                text(title, 24.0, FontWeight::W600),
                text(description, 14.0, FontWeight::W400),
            ])
            .main_axis_alignment(MainAxisAlignment::End)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(4.0),
        )
        .into()
}

fn details() -> Route {
    let opacity = OpacityController::new();
    opacity.set_opacity(0.0);
    opacity.animate_to(1.0, TRANSITION, Instant::now());
    let translation = TranslationController::new();
    translation.set_offset(Offset::new(120.0, 0.0));
    translation.animate_to(Offset::ZERO, TRANSITION, Instant::now());
    let page = screen("Details", "This route faded and slid in.", TEAL);
    Route::new("details", page).transition(RouteTransition::FadeSlide {
        opacity,
        translation,
    })
}

/// A raised surface for the dialog and the sheet.
fn panel(ui: &Ui, width: f32, title: &str, text: &str) -> Widget {
    SizedBox::new()
        .width(width)
        .child(ui.card(ui.stack([ui.title(title).into(), ui.muted(text).into()])))
        .into()
}

fn main() {
    let navigator = Navigator::new();
    let overlay = Overlay::new();
    let revision = Signal::new(0_u32);
    navigator.push(Route::new(
        "home",
        screen("Home", "The first route of the stack.", BLUE),
    ));

    // Redraw on every stack change, including pops from the system back.
    let observed = revision.clone();
    let redraw = navigator.observe(move |_| observed.update(|value| *value += 1));

    let mut options = WindowOptions::new("Navigation");
    options.initial_logical_size = Size::new(800.0, 780.0);
    let app = Application::new_with_options(options, move |cx| {
        let _ = &redraw;
        let _ = revision.get();
        let ui = Ui::new(cx);
        let page = page(&ui, &navigator, &overlay, &revision);

        let mut layers = vec![page];
        for entry in overlay.entries() {
            if let Some(barrier) = entry.barrier {
                layers.push(Positioned::fill(Container::new().color(barrier.color)).into());
            }
            layers.push(entry.child);
        }
        // Fill the window, so a barrier covers all of it.
        ui.app(Stack::aligned(Alignment::CENTER, layers).fit(StackFit::Expand))
    })
    .expect("valid navigation showcase application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native navigation showcase application");
}

fn page(ui: &Ui, navigator: &Navigator, overlay: &Overlay, revision: &Signal<u32>) -> Widget {
    let current = navigator.current().expect("home route remains mounted");
    // Overlays have no observer of their own, so every change asks for a build.
    let changing = |change: Box<dyn Fn()>| {
        let revision = revision.clone();
        move || {
            change();
            revision.update(|value| *value += 1);
        }
    };

    let push = navigator.clone();
    let push = changing(Box::new(move || {
        let _ = push.push(details());
    }));
    let (look, dialogs) = (ui.clone(), overlay.clone());
    let dialog = changing(Box::new(move || {
        let text = "The page behind is dimmed. Close the overlay to go back to it.";
        let dialog = panel(&look, 340.0, "Dialog", text);
        dialogs.show_dialog(Dialog::new(Center::new(dialog)));
    }));
    let (look, sheets) = (ui.clone(), overlay.clone());
    let sheet = changing(Box::new(move || {
        let sheet = panel(&look, 420.0, "Bottom sheet", "Sits at the bottom edge.");
        sheets.show_bottom_sheet(BottomSheet::new(Align::new(
            Alignment::BOTTOM_CENTER,
            Padding::all(12.0, sheet),
        )));
    }));
    let (pages, overlays) = (navigator.clone(), overlay.clone());
    let back = changing(Box::new(move || {
        if overlays.remove_top().is_none() && pages.can_pop() {
            let _ = pages.pop();
        }
    }));

    let routes = navigator.routes();
    let mut path = Vec::new();
    for route in &routes {
        if !path.is_empty() {
            path.push(ui.icon(icons::CHEVRON_RIGHT, 14.0));
        }
        path.push(ui.strong(route.name.to_string()).into());
    }
    let sections = [
        ui.section(
            "Navigator",
            "Routes stay mounted below the one on top.",
            ui.stack([
                ui.flow(path),
                current.presented_child(),
                ui.flow([
                    FilledButton::new("Push fade + slide").on_click(push).into(),
                    OutlinedButton::new("Pop / close overlay")
                        .on_click(back)
                        .into(),
                ]),
            ]),
        ),
        ui.section(
            "Overlay",
            "Dialogs and sheets float above every route.",
            ui.stack([
                ui.fact("Routes on the stack", routes.len().to_string()),
                ui.fact("Overlay entries", overlay.entries().len().to_string()),
                ui.flow([
                    OutlinedButton::new("Show dialog").on_click(dialog).into(),
                    OutlinedButton::new("Show sheet").on_click(sheet).into(),
                ]),
            ]),
        ),
    ];
    SingleChildScrollView::new(ui.column(
        "Navigation",
        "Push routes, open overlays, and go back through them.",
        sections,
    ))
    .into()
}

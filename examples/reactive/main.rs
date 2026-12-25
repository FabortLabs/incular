//! Values that follow a Signal by themselves: a `Memo` that derives, an
//! `Effect` that reacts, and an `Action` that runs async work.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::reactive::{Action, ActionState, Effect, Memo};
use incular::text::TextEditingController;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const TOPICS: [&str; 5] = [
    "Rust signals",
    "Rust widgets",
    "Layout",
    "Painting",
    "Text input",
];

fn main() {
    let count = Signal::new(0_u32);
    let doubled = Memo::new({
        let count = count.clone();
        move || count.get() * 2
    });
    let logger = Effect::new({
        let count = count.clone();
        move || println!("count changed: {}", count.get())
    });
    let request =
        Action::<u32, String, ()>::new(|value| async move { Ok(format!("Finished with {value}")) });
    // A deterministic async service keeps this example runnable offline.
    let search = Action::<String, Vec<String>, ()>::new(|query| async move {
        let query = query.to_lowercase();
        Ok(TOPICS
            .into_iter()
            .filter(|title| title.to_lowercase().contains(&query))
            .map(str::to_owned)
            .collect())
    });
    let query = TextEditingController::with_text("rust");
    let focus = FocusNode::new();

    let mut options = WindowOptions::new("Reactive state");
    options.initial_logical_size = Size::new(800.0, 640.0);
    let app = Application::new_with_options(options, move |cx| {
        logger.mount();
        let ui = Ui::new(cx);
        let increment = count.clone();
        let (run, current) = (request.clone(), count.clone());
        let counter = ui.section(
            "Signal, Memo and Effect",
            "The memo doubles the count, the effect prints it to the terminal.",
            ui.stack([
                ui.fact("Count", count.get().to_string()),
                ui.fact("Doubled", doubled.get().to_string()),
                ui.flow([FilledButton::new("Increment")
                    .on_click(move || increment.update(|value| *value += 1))
                    .into()]),
            ]),
        );
        let action = ui.section(
            "Action",
            "Runs async work and keeps its state.",
            ui.stack([
                ui.fact("State", describe(request.state(), Clone::clone)),
                ui.flow([OutlinedButton::new("Run action")
                    .on_click(move || {
                        let _ = run.dispatch(current.get());
                    })
                    .into()]),
            ]),
        );
        let (dispatch, text) = (search.clone(), query.clone());
        let results = describe(search.state(), |titles: &Vec<String>| match titles.len() {
            0 => "Nothing found".to_owned(),
            _ => titles.join(", "),
        });
        let search = ui.section(
            "Search",
            "The same, started with the text of a field.",
            ui.stack([
                Row::new([
                    Expanded::new(ui.field(&query, &focus).placeholder("Search topics")).into(),
                    Widget::from(OutlinedButton::new("Search").on_click(move || {
                        let _ = dispatch.dispatch(text.text());
                    })),
                ])
                .spacing(12.0)
                .into(),
                ui.muted(results).into(),
            ]),
        );
        ui.page(
            "Reactive state",
            "Reading a value subscribes to it; changing it rebuilds its readers.",
            [ui.pair(counter, action), search],
        )
    })
    .expect("valid reactive application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native reactive application");
}

fn describe<T>(state: ActionState<T, ()>, ready: impl Fn(&T) -> String) -> String {
    match &state {
        ActionState::Idle => "Not started".to_owned(),
        ActionState::Loading => "Running…".to_owned(),
        ActionState::Ready(value) => ready(value),
        ActionState::Error(_) => "Failed".to_owned(),
    }
}

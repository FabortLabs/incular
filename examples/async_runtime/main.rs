//! Work that belongs to a component: a timer, a job on a worker thread, and a
//! task that is cancelled with its scope. The results arrive on the UI thread,
//! where they may write signals. Natively the work runs on Tokio; in a browser
//! it runs as page microtasks.

use incular::material::CircularProgressIndicator;
use incular::prelude::*;
use incular::runtime::{Task, TaskFailure};
use std::{cell::OnceCell, time::Duration};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    // The root builder only reads signals. They start as `Loading`, so the
    // first build can show them before any work has finished.
    let timer = Signal::new(AsyncValue::<String>::Loading);
    let sum = Signal::new(AsyncValue::<String>::Loading);
    let scoped = OnceCell::new();

    let mut options = WindowOptions::new("Async runtime");
    options.initial_logical_size = Size::new(720.0, 500.0);
    let app = Application::new_with_options(options, move |cx| {
        let scoped = scoped.get_or_init(|| {
            start_timer(cx, &timer);
            start_sum(cx, &sum);
            cancel_with_scope(cx)
        });
        let ui = Ui::new(cx);
        ui.page(
            "Async runtime",
            "The window keeps answering while tasks run, and wakes up when one is done.",
            [ui.section(
                "Tasks",
                "Started by the first build.",
                ui.stack([
                    task(&ui, "Timer", &timer.get()),
                    ui.divider(),
                    task(&ui, "Sum on a worker thread", &sum.get()),
                    ui.divider(),
                    task(
                        &ui,
                        "Task in a closed scope",
                        &scoped.value().map(|()| "Finished".to_owned()),
                    ),
                ]),
            )],
        )
    })
    .expect("valid async application");
    // Libraries can use Tokio directly. Such a task lives as long as the app,
    // not as long as a component. Browsers have no Tokio.
    #[cfg(not(target_arch = "wasm32"))]
    app.tokio_handle().spawn(async {});
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native async runtime application");
}

fn start_timer(cx: &BuildContext, state: &Signal<AsyncValue<String>>) {
    let state = state.clone();
    cx.spawn_into(
        async {
            incular::runtime::sleep(Duration::from_millis(650)).await;
            "Rang after 650 ms".to_owned()
        },
        move |result, _| {
            state.set(finished(result));
        },
    );
}

fn start_sum(cx: &BuildContext, state: &Signal<AsyncValue<String>>) {
    let state = state.clone();
    cx.spawn_blocking(
        || (1_u64..=25_000).sum::<u64>(),
        move |result, _| {
            state.set(finished(
                result.map(|sum| format!("1 + 2 + … + 25000 = {sum}")),
            ));
        },
    );
}

fn finished(result: Result<String, TaskFailure>) -> AsyncValue<String> {
    result.map_or_else(AsyncValue::Error, AsyncValue::Ready)
}

/// Closing a scope cancels the tasks in it, so none of them can write to a
/// component that is gone.
fn cancel_with_scope(cx: &BuildContext) -> Task<()> {
    let scope = cx.task_scope();
    let task = cx.spawn_in(&scope, async {
        incular::runtime::sleep(Duration::from_secs(30)).await;
    });
    scope.cancel();
    task
}

fn task(ui: &Ui, name: &str, state: &AsyncValue<String>) -> Widget {
    let (mark, note) = match state {
        AsyncValue::Idle | AsyncValue::Loading => {
            let spinner = CircularProgressIndicator::new()
                .size(20.0)
                .stroke_width(2.0);
            (spinner.into(), "Running…".to_owned())
        }
        AsyncValue::Ready(message) => (
            icons::icon(icons::CIRCLE_CHECK, 20.0, ui.colors.tertiary),
            message.clone(),
        ),
        AsyncValue::Error(TaskFailure::Cancelled) => (
            icons::icon(icons::CIRCLE_X, 20.0, ui.colors.on_surface_variant),
            "Cancelled with its scope".to_owned(),
        ),
        AsyncValue::Error(error) => (
            icons::icon(icons::ALERT, 20.0, ui.colors.error),
            format!("Failed: {error:?}"),
        ),
    };
    let text = Column::new([ui.strong(name), ui.muted(note)])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start);
    Row::new([mark, Expanded::new(text).into()])
        .spacing(14.0)
        .into()
}
